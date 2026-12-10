use super::{CommandCallback, Environment, RunError, direct, service};
use crate::{OfficeWorkers, ProgressCallback};
use std::path::PathBuf;

/// Execution context for embeddings whose Office helper is not beside the calling program.
#[derive(Clone)]
pub struct RunContext {
    pub(super) office_executable: PathBuf,
    pub(super) environment: Environment,
    pub(super) events: Option<ProgressCallback>,
    pub(super) command_events: Option<CommandCallback>,
    pub(super) warnings: Option<direct::WarningCallback>,
}

impl RunContext {
    /// Creates a context with an explicit Office helper executable.
    ///
    /// `path` must be absolute and point to a trusted `mineru-office-convert[.exe]`.
    pub fn with_office_executable(path: PathBuf) -> Result<Self, RunError> {
        if !path.is_absolute() {
            return Err(RunError::new("office helper path must be absolute"));
        }
        Ok(Self {
            office_executable: path,
            environment: Environment::process(),
            events: None,
            command_events: None,
            warnings: None,
        })
    }

    pub(super) fn process_default() -> Result<Self, RunError> {
        let executable = std::env::current_exe().map_err(RunError::new)?;
        Self::with_office_executable(executable.with_file_name(if cfg!(windows) {
            "mineru-office-convert.exe"
        } else {
            "mineru-office-convert"
        }))
    }

    #[cfg(test)]
    pub(super) fn office_workers(&self) -> OfficeWorkers {
        OfficeWorkers::with_executable(self.office_executable.clone())
    }

    pub(super) fn office_workers_with_policy(
        &self,
        limits: service::OfficeLimits,
        ooxml: service::OoxmlLimits,
    ) -> OfficeWorkers {
        OfficeWorkers::with_executable_and_policy(self.office_executable.clone(), limits, ooxml)
    }

    pub(super) fn with_output(
        mut self,
        events: CommandCallback,
        warnings: direct::WarningCallback,
    ) -> Self {
        self.command_events = Some(events);
        self.warnings = Some(warnings);
        self
    }
}
