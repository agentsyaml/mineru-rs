use crate::SamplingParams;
use bytes::Bytes;
use std::{fmt, path::PathBuf};

use super::lease::VlmPriority;

#[derive(Clone)]
pub enum VlmImageInput {
    Path(PathBuf),
    Bytes {
        data: Bytes,
        media_type: Option<String>,
    },
    DataUrl(String),
    Base64 {
        data: String,
        media_type: Option<String>,
    },
    RemoteUrl(url::Url),
    None,
}
impl fmt::Debug for VlmImageInput {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Path(_) => f
                .debug_struct("VlmImageInput::Path")
                .field("configured", &true)
                .finish(),
            Self::Bytes { data, media_type } => f
                .debug_struct("VlmImageInput::Bytes")
                .field("byte_len", &data.len())
                .field("media_type", media_type)
                .finish(),
            Self::DataUrl(data) => f
                .debug_struct("VlmImageInput::DataUrl")
                .field("data_url_len", &data.len())
                .finish(),
            Self::Base64 { data, media_type } => f
                .debug_struct("VlmImageInput::Base64")
                .field("base64_len", &data.len())
                .field("media_type", media_type)
                .finish(),
            Self::RemoteUrl(_) => f
                .debug_struct("VlmImageInput::RemoteUrl")
                .field("configured", &true)
                .finish(),
            Self::None => f.write_str("VlmImageInput::None"),
        }
    }
}
#[derive(Debug, Clone)]
pub struct VlmEncodedImage {
    pub data: Bytes,
    pub media_type: String,
    pub width: u32,
    pub height: u32,
}
#[derive(Clone, Default)]
pub struct VlmRequest {
    pub images: Vec<VlmImageInput>,
    pub prompt: Option<String>,
    pub sampling: Option<SamplingParams>,
    pub priority: VlmPriority,
}
impl fmt::Debug for VlmRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("VlmRequest")
            .field("images", &self.images)
            .field("prompt_configured", &self.prompt.is_some())
            .field("prompt_len", &self.prompt.as_ref().map(String::len))
            .field("sampling", &self.sampling)
            .field("priority", &self.priority)
            .finish()
    }
}
#[derive(Clone)]
pub struct VlmCompletion {
    pub text: String,
    pub finish_reason: String,
    pub request_id: Option<String>,
}
impl fmt::Debug for VlmCompletion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("VlmCompletion")
            .field("text_len", &self.text.len())
            .field("finish_reason", &self.finish_reason)
            .field("request_id_configured", &self.request_id.is_some())
            .finish()
    }
}
