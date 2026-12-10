mod client;
mod origin;
mod payload;
mod upload;

pub(crate) use client::MineruApiClient;
// Kept at the historical module root so intra-module paths stay stable.
#[allow(unused_imports)]
pub use client::{Timing, whole_operation_timeout};
#[allow(unused_imports)]
pub use origin::{
    OriginFingerprint, RawAuthority, canonicalize_submit_response, canonicalize_submitted_task_url,
    has_userinfo, invalid_task_url, parse_task_url, raw_authority, redirect_policy, same_origin,
    validate_task_url,
};
#[allow(unused_imports)]
pub use payload::{DIAG_BODY_CAP, checked_body_len, safe_json, submit_response};
#[allow(unused_imports)]
pub use upload::{exact_upload_stream, mime_for, open_upload, upload_part};

#[cfg(test)]
mod tests;
