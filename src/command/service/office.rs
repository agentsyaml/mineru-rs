use super::ServiceOverrides;
use super::config::{merge, parse_service_overrides};
use super::constants::{
    OFFICE_ACTIVE_PROCESS_ENV, OFFICE_ADDRESS_SPACE_ENV, OFFICE_CPU_ENV, OFFICE_INPUT_ENV,
    OFFICE_JOB_MEMORY_ENV, OFFICE_JOB_TIME_ENV, OFFICE_NOFILE_ENV, OFFICE_OUTPUT_ENV,
    OFFICE_PROCESS_MEMORY_ENV, OFFICE_PROCESS_TIME_ENV, OFFICE_STDERR_ENV, OFFICE_WALL_ENV,
};
use crate::document_limits::{GIB, MIB};
use std::{ffi::OsString, time::Duration};

/// Resolved Office helper resource policy, frozen at startup and stored in `OfficeWorkers`.
///
/// The same values are written into the explicit child environment so the helper reads them
/// exactly once at startup and never re-reads a drifting process environment.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OfficeLimits {
    pub input_bytes: usize,
    pub output_bytes: usize,
    pub stderr_bytes: usize,
    pub wall: Duration,
    pub cpu_seconds: u64,
    pub nofile: u64,
    pub address_space_bytes: u64,
    pub active_process_limit: u32,
    pub process_memory_bytes: u64,
    pub job_memory_bytes: u64,
    pub process_time_seconds: u64,
    pub job_time_seconds: u64,
}

impl Default for OfficeLimits {
    fn default() -> Self {
        Self {
            input_bytes: 32 * MIB as usize,
            output_bytes: 64 * MIB as usize,
            stderr_bytes: 4096,
            wall: Duration::from_secs(180),
            cpu_seconds: 120,
            nofile: 256,
            address_space_bytes: GIB,
            active_process_limit: 8,
            process_memory_bytes: GIB,
            job_memory_bytes: GIB,
            process_time_seconds: 120,
            job_time_seconds: 120,
        }
    }
}

impl OfficeLimits {
    pub fn resolve(
        environment: &impl Fn(&str) -> Option<OsString>,
        overrides: &ServiceOverrides,
    ) -> Result<Self, String> {
        let defaults = Self::default();
        let env = parse_service_overrides(environment)?;
        let merged = merge(&env, overrides);
        let input = merged.office_input_bytes.unwrap_or(defaults.input_bytes);
        let output = merged.office_output_bytes.unwrap_or(defaults.output_bytes);
        let stderr = merged.office_stderr_bytes.unwrap_or(defaults.stderr_bytes);
        let wall = Duration::from_secs(
            merged
                .office_wall_seconds
                .unwrap_or(defaults.wall.as_secs()),
        );
        let limits = Self {
            input_bytes: input,
            output_bytes: output,
            stderr_bytes: stderr,
            wall,
            cpu_seconds: merged.office_cpu_seconds.unwrap_or(defaults.cpu_seconds),
            nofile: merged.office_nofile.unwrap_or(defaults.nofile),
            address_space_bytes: merged
                .office_address_space_bytes
                .unwrap_or(defaults.address_space_bytes),
            active_process_limit: merged
                .office_active_process_limit
                .unwrap_or(defaults.active_process_limit),
            process_memory_bytes: merged
                .office_process_memory_bytes
                .unwrap_or(defaults.process_memory_bytes),
            job_memory_bytes: merged
                .office_job_memory_bytes
                .unwrap_or(defaults.job_memory_bytes),
            process_time_seconds: merged
                .office_process_time_seconds
                .unwrap_or(defaults.process_time_seconds),
            job_time_seconds: merged
                .office_job_time_seconds
                .unwrap_or(defaults.job_time_seconds),
        };
        limits.validate()?;
        Ok(limits)
    }

    pub fn validate(self) -> Result<Self, String> {
        if self.input_bytes == 0
            || self.output_bytes == 0
            || self.stderr_bytes == 0
            || self.wall.is_zero()
            || self.cpu_seconds == 0
            || self.nofile == 0
            || self.address_space_bytes == 0
            || self.active_process_limit == 0
            || self.process_memory_bytes == 0
            || self.job_memory_bytes == 0
            || self.process_time_seconds == 0
            || self.job_time_seconds == 0
        {
            return Err("office limits must be positive".into());
        }
        Ok(self)
    }

    /// Returns the resolved policy as explicit child-environment pairs.
    pub fn child_env(&self) -> Vec<(OsString, OsString)> {
        let text = |value: u64| OsString::from(value.to_string());
        let value = |seconds: u64| OsString::from(seconds.to_string());
        vec![
            (OFFICE_INPUT_ENV.into(), text(self.input_bytes as u64)),
            (OFFICE_OUTPUT_ENV.into(), text(self.output_bytes as u64)),
            (OFFICE_STDERR_ENV.into(), text(self.stderr_bytes as u64)),
            (OFFICE_WALL_ENV.into(), value(self.wall.as_secs())),
            (OFFICE_CPU_ENV.into(), text(self.cpu_seconds)),
            (OFFICE_NOFILE_ENV.into(), text(self.nofile)),
            (
                OFFICE_ADDRESS_SPACE_ENV.into(),
                text(self.address_space_bytes),
            ),
            (
                OFFICE_ACTIVE_PROCESS_ENV.into(),
                text(self.active_process_limit as u64),
            ),
            (
                OFFICE_PROCESS_MEMORY_ENV.into(),
                text(self.process_memory_bytes),
            ),
            (OFFICE_JOB_MEMORY_ENV.into(), text(self.job_memory_bytes)),
            (
                OFFICE_PROCESS_TIME_ENV.into(),
                text(self.process_time_seconds),
            ),
            (OFFICE_JOB_TIME_ENV.into(), text(self.job_time_seconds)),
        ]
    }

    /// Writes the resolved policy into an explicit child environment before spawn.
    pub fn apply_to_child_env(&self, command: &mut tokio::process::Command) {
        for (name, value) in self.child_env() {
            command.env(name, value);
        }
    }

    /// Reads the parent-provided child environment exactly once at helper startup.
    pub fn from_child_env() -> Self {
        let read_u64 = |name: &str| {
            std::env::var(name)
                .ok()
                .and_then(|value| value.trim().parse::<u64>().ok())
                .filter(|value| *value > 0)
        };
        let read_usize = |name: &str| {
            std::env::var(name)
                .ok()
                .and_then(|value| value.trim().parse::<usize>().ok())
                .filter(|value| *value > 0)
        };
        let read_u32 = |name: &str| {
            std::env::var(name)
                .ok()
                .and_then(|value| value.trim().parse::<u32>().ok())
                .filter(|value| *value > 0)
        };
        let defaults = Self::default();
        Self {
            input_bytes: read_usize(OFFICE_INPUT_ENV).unwrap_or(defaults.input_bytes),
            output_bytes: read_usize(OFFICE_OUTPUT_ENV).unwrap_or(defaults.output_bytes),
            stderr_bytes: read_usize(OFFICE_STDERR_ENV).unwrap_or(defaults.stderr_bytes),
            wall: Duration::from_secs(read_u64(OFFICE_WALL_ENV).unwrap_or(defaults.wall.as_secs())),
            cpu_seconds: read_u64(OFFICE_CPU_ENV).unwrap_or(defaults.cpu_seconds),
            nofile: read_u64(OFFICE_NOFILE_ENV).unwrap_or(defaults.nofile),
            address_space_bytes: read_u64(OFFICE_ADDRESS_SPACE_ENV)
                .unwrap_or(defaults.address_space_bytes),
            active_process_limit: read_u32(OFFICE_ACTIVE_PROCESS_ENV)
                .unwrap_or(defaults.active_process_limit),
            process_memory_bytes: read_u64(OFFICE_PROCESS_MEMORY_ENV)
                .unwrap_or(defaults.process_memory_bytes),
            job_memory_bytes: read_u64(OFFICE_JOB_MEMORY_ENV).unwrap_or(defaults.job_memory_bytes),
            process_time_seconds: read_u64(OFFICE_PROCESS_TIME_ENV)
                .unwrap_or(defaults.process_time_seconds),
            job_time_seconds: read_u64(OFFICE_JOB_TIME_ENV).unwrap_or(defaults.job_time_seconds),
        }
    }
}
