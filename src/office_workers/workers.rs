use bytes::Bytes;
use std::{collections::HashMap, ffi::OsString, path::PathBuf, sync::Arc, time::Duration};
use tokio::{
    sync::{Mutex, oneshot, watch},
    task::JoinSet,
};

use super::owner::owner;
#[cfg(test)]
use super::probe::TestProbe;
use super::types::{ConvertMode, OfficeConvertError};

struct State {
    accepting: bool,
    next: u64,
    owners: JoinSet<()>,
    cancels: HashMap<u64, watch::Sender<bool>>,
}
#[derive(Clone)]
#[doc(hidden)]
pub struct OfficeWorkers {
    executable: PathBuf,
    prefix: Vec<OsString>,
    pub(super) limits: crate::command::service::OfficeLimits,
    ooxml: crate::command::service::OoxmlLimits,
    state: Arc<Mutex<State>>,
    #[cfg(test)]
    pub(super) probe: Arc<TestProbe>,
    #[cfg(test)]
    pub(super) ready: Option<PathBuf>,
}
struct CancelGuard(Option<watch::Sender<bool>>);
impl CancelGuard {
    fn disarm(&mut self) {
        self.0.take();
    }
}
impl Drop for CancelGuard {
    fn drop(&mut self) {
        if let Some(cancel) = self.0.take() {
            let _ = cancel.send(true);
        }
    }
}

impl OfficeWorkers {
    #[cfg(test)]
    pub(crate) fn executable(&self) -> &std::path::Path {
        &self.executable
    }

    #[doc(hidden)]
    pub fn new() -> Result<Self, OfficeConvertError> {
        let executable = std::env::current_exe()
            .map_err(|_| OfficeConvertError::Unavailable)?
            .with_file_name(if cfg!(windows) {
                "mineru-office-convert.exe"
            } else {
                "mineru-office-convert"
            });
        Ok(Self::with_executable(executable))
    }
    #[doc(hidden)]
    pub fn with_executable(executable: PathBuf) -> Self {
        Self::with_executable_and_limits(
            executable,
            crate::command::service::OfficeLimits::default(),
        )
    }

    /// Crate-private construction with a frozen Phase-1B office resource policy. The resolved
    /// limits are enforced in this parent and written into the explicit child environment so the
    /// helper reads them exactly once at startup.
    pub(crate) fn with_executable_and_limits(
        executable: PathBuf,
        limits: crate::command::service::OfficeLimits,
    ) -> Self {
        Self::with_executable_and_policy(
            executable,
            limits,
            crate::command::service::OoxmlLimits::default_resolved(),
        )
    }

    /// Crate-private construction with the frozen office AND OOXML policy; both are written into
    /// the explicit child environment so the helper's own preflight honors the same limits.
    pub(crate) fn with_executable_and_policy(
        executable: PathBuf,
        limits: crate::command::service::OfficeLimits,
        ooxml: crate::command::service::OoxmlLimits,
    ) -> Self {
        Self {
            executable,
            prefix: Vec::new(),
            limits,
            ooxml,
            state: Arc::new(Mutex::new(State {
                accepting: true,
                next: 0,
                owners: JoinSet::new(),
                cancels: HashMap::new(),
            })),
            #[cfg(test)]
            probe: Arc::new(TestProbe::default()),
            #[cfg(test)]
            ready: None,
        }
    }
    #[cfg(test)]
    pub(crate) fn with_test_executable(executable: PathBuf) -> Self {
        Self {
            executable,
            prefix: vec![
                "--exact".into(),
                "office_workers::tests::fake_child".into(),
                "--nocapture".into(),
            ],
            limits: crate::command::service::OfficeLimits::default(),
            ooxml: crate::command::service::OoxmlLimits::default_resolved(),
            state: Arc::new(Mutex::new(State {
                accepting: true,
                next: 0,
                owners: JoinSet::new(),
                cancels: HashMap::new(),
            })),
            probe: Arc::new(TestProbe::default()),
            ready: None,
        }
    }
    #[doc(hidden)]
    pub async fn convert(
        &self,
        format: &'static str,
        input: impl Into<Bytes>,
        timeout: Duration,
    ) -> Result<Vec<u8>, OfficeConvertError> {
        self.convert_with_warning(format, input, timeout)
            .await
            .map(|(pdf, _)| pdf)
    }
    pub(crate) async fn convert_with_warning(
        &self,
        format: &'static str,
        input: impl Into<Bytes>,
        timeout: Duration,
    ) -> Result<(Vec<u8>, Option<String>), OfficeConvertError> {
        self.convert_inner(format, input, timeout, ConvertMode::Pdf)
            .await
    }
    #[doc(hidden)]
    pub async fn convert_legacy_pdf(
        &self,
        format: &'static str,
        input: impl Into<Bytes>,
        timeout: Duration,
    ) -> Result<Vec<u8>, OfficeConvertError> {
        self.convert_legacy_pdf_with_warning(format, input, timeout)
            .await
            .map(|(pdf, _)| pdf)
    }
    pub(crate) async fn convert_legacy_pdf_with_warning(
        &self,
        format: &'static str,
        input: impl Into<Bytes>,
        timeout: Duration,
    ) -> Result<(Vec<u8>, Option<String>), OfficeConvertError> {
        self.convert_inner(format, input, timeout, ConvertMode::LegacyPdf)
            .await
    }
    /// Legacy-family text extraction: converts to Markdown with the same bounded subprocess
    /// skeleton as [`Self::convert`], validating the output as UTF-8 text instead of a PDF.
    #[doc(hidden)]
    pub async fn convert_text(
        &self,
        format: &'static str,
        input: impl Into<Bytes>,
        timeout: Duration,
    ) -> Result<Vec<u8>, OfficeConvertError> {
        self.convert_text_with_warning(format, input, timeout)
            .await
            .map(|(text, _)| text)
    }
    pub(crate) async fn convert_text_with_warning(
        &self,
        format: &'static str,
        input: impl Into<Bytes>,
        timeout: Duration,
    ) -> Result<(Vec<u8>, Option<String>), OfficeConvertError> {
        self.convert_inner(format, input, timeout, ConvertMode::Markdown)
            .await
    }
    /// Native local PDF assessment and extraction. The helper emits Markdown only after the
    /// bounded child-side assessment accepts the document.
    #[doc(hidden)]
    pub async fn convert_native_pdf(
        &self,
        input: impl Into<Bytes>,
        max_pages: usize,
        max_output_bytes: usize,
        timeout: Duration,
    ) -> Result<Vec<u8>, OfficeConvertError> {
        self.convert_native_pdf_with_warning(input, max_pages, max_output_bytes, timeout)
            .await
            .map(|(text, _)| text)
    }
    pub(crate) async fn convert_native_pdf_with_warning(
        &self,
        input: impl Into<Bytes>,
        max_pages: usize,
        max_output_bytes: usize,
        timeout: Duration,
    ) -> Result<(Vec<u8>, Option<String>), OfficeConvertError> {
        self.convert_inner(
            "pdf",
            input,
            timeout,
            ConvertMode::NativePdf {
                max_pages,
                max_output_bytes,
            },
        )
        .await
    }
    pub(super) async fn convert_inner(
        &self,
        format: &'static str,
        input: impl Into<Bytes>,
        timeout: Duration,
        mode: ConvertMode,
    ) -> Result<(Vec<u8>, Option<String>), OfficeConvertError> {
        let input = input.into();
        let limits = self.limits;
        let ooxml = self.ooxml;
        if input.len() > limits.input_bytes {
            return Err(OfficeConvertError::Failed(format!(
                "input too large: office input exceeds limit of {} bytes; limit {} bytes; raise with --office-input-bytes or MINERU_OFFICE_INPUT_BYTES",
                input.len(),
                limits.input_bytes
            )));
        }
        if timeout.is_zero() {
            return Err(OfficeConvertError::Failed("invalid timeout".into()));
        }
        if let ConvertMode::NativePdf {
            max_pages,
            max_output_bytes,
        } = mode
            && (max_pages == 0 || max_output_bytes == 0 || max_output_bytes > limits.output_bytes)
        {
            return Err(OfficeConvertError::Failed(
                "invalid native PDF request".into(),
            ));
        }
        let (result_tx, result_rx) = oneshot::channel();
        let (cancel_tx, cancel_rx) = watch::channel(false);
        {
            let mut state = self.state.lock().await;
            while state.owners.try_join_next().is_some() {}
            if !state.accepting {
                return Err(OfficeConvertError::Draining);
            }
            let id = state.next;
            state.next = state.next.wrapping_add(1);
            state.cancels.insert(id, cancel_tx.clone());
            let executable = self.executable.clone();
            let prefix = self.prefix.clone();
            let state_ref = self.state.clone();
            #[cfg(test)]
            let probe = self.probe.clone();
            #[cfg(test)]
            let ready = self.ready.clone();
            state.owners.spawn(async move {
                #[cfg(test)]
                let result = owner(
                    executable, prefix, format, input, timeout, cancel_rx, limits, ooxml, mode,
                    probe, ready,
                )
                .await;
                #[cfg(not(test))]
                let result = owner(
                    executable, prefix, format, input, timeout, cancel_rx, limits, ooxml, mode,
                )
                .await;
                let _ = result_tx.send(result);
                state_ref.lock().await.cancels.remove(&id);
            });
            id
        };
        let mut guard = CancelGuard(Some(cancel_tx));
        let result = result_rx
            .await
            .map_err(|_| OfficeConvertError::Failed("owner stopped".into()))?;
        guard.disarm();
        result
    }
    #[doc(hidden)]
    pub async fn drain(&self) {
        let mut state = self.state.lock().await;
        state.accepting = false;
        for (_, cancel) in std::mem::take(&mut state.cancels) {
            let _ = cancel.send(true);
        }
        let mut owners = std::mem::replace(&mut state.owners, JoinSet::new());
        drop(state);
        while owners.join_next().await.is_some() {}
    }
}
