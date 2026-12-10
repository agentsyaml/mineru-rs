use reqwest::StatusCode;

use crate::VlmError;

pub(super) fn protocol(op: &'static str, msg: &str) -> VlmError {
    VlmError::Protocol {
        operation: op,
        message: msg.into(),
    }
}
pub(super) fn limit(resource: &'static str, limit: usize, actual: usize) -> VlmError {
    VlmError::LimitExceeded {
        resource,
        limit: limit as u64,
        actual: actual as u64,
    }
}

pub(super) fn transport(op: &'static str, e: &reqwest::Error) -> VlmError {
    if e.is_timeout() {
        VlmError::Timeout { operation: op }
    } else {
        VlmError::Transport {
            operation: op,
            message: "request failed".into(),
        }
    }
}
pub(super) fn retry_error(e: &reqwest::Error) -> bool {
    e.is_timeout() || e.is_connect() || e.is_request()
}
pub(super) fn retry_status(s: StatusCode) -> bool {
    s == StatusCode::TOO_MANY_REQUESTS || s == StatusCode::REQUEST_TIMEOUT || s.is_server_error()
}
