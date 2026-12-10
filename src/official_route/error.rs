use crate::VlmError;

pub(super) fn map(error: crate::Error) -> VlmError {
    match error {
        crate::Error::LimitExceeded {
            resource,
            limit,
            actual,
        } => VlmError::LimitExceeded {
            resource,
            limit,
            actual,
        },
        crate::Error::Timeout { operation } => VlmError::Timeout { operation },
        crate::Error::InvalidInput(message) => VlmError::InvalidInput(message),
        crate::Error::Pdf(message) => VlmError::Pdf(message),
        crate::Error::Image(message) => VlmError::InvalidInput(message),
        crate::Error::Io(error) => VlmError::Io {
            operation: "official PDF",
            message: error.to_string(),
        },
        error => VlmError::Pdf(error.to_string()),
    }
}
