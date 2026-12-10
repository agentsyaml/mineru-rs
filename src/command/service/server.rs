use super::ServiceOverrides;
use super::config::{merge, parse_service_overrides};
use crate::document_limits::{GIB, MIB};
use std::ffi::OsString;

/// Task-service request caps, owned by the `mineru-api` CLI.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ServerLimits {
    pub record_cap: usize,
    pub file_bytes: u64,
    pub body_bytes: usize,
    pub text_bytes: usize,
    pub text_total_bytes: usize,
    pub form_fields: usize,
}

impl ServerLimits {
    pub fn default_resolved() -> Self {
        Self {
            record_cap: 32,
            file_bytes: GIB,
            body_bytes: (GIB + MIB) as usize,
            text_bytes: 64 * 1024,
            text_total_bytes: 256 * 1024,
            form_fields: 32,
        }
    }

    pub fn resolve(
        environment: &impl Fn(&str) -> Option<OsString>,
        overrides: &ServiceOverrides,
    ) -> Result<Self, String> {
        let defaults = Self::default_resolved();
        let env = parse_service_overrides(environment)?;
        let merged = merge(&env, overrides);
        let limits = Self {
            record_cap: merged.server_record_cap.unwrap_or(defaults.record_cap),
            file_bytes: merged.server_file_cap.unwrap_or(defaults.file_bytes),
            body_bytes: merged.server_body_cap.unwrap_or(defaults.body_bytes),
            text_bytes: merged.server_text_cap.unwrap_or(defaults.text_bytes),
            text_total_bytes: merged
                .server_text_total_cap
                .unwrap_or(defaults.text_total_bytes),
            form_fields: merged
                .server_form_fields_cap
                .unwrap_or(defaults.form_fields),
        };
        limits.validate()?;
        Ok(limits)
    }

    pub fn validate(self) -> Result<Self, String> {
        if self.record_cap == 0
            || self.file_bytes == 0
            || self.body_bytes == 0
            || self.text_bytes == 0
            || self.text_total_bytes == 0
            || self.form_fields == 0
        {
            return Err("task-service limits must be positive".into());
        }
        Ok(self)
    }
}
