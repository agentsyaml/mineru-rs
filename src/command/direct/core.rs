pub(super) type DirectError = Box<dyn std::error::Error + Send + Sync + 'static>;

pub(super) fn err(s: impl Into<String>) -> DirectError {
    s.into().into()
}
pub(super) fn clean(v: Option<String>, name: &str) -> Result<Option<String>, DirectError> {
    v.map(|v| {
        let v = v.trim().to_owned();
        if v.is_empty() || v.chars().any(char::is_control) {
            Err(err(format!(
                "{name} must be nonempty and contain no control characters"
            )))
        } else {
            Ok(v)
        }
    })
    .transpose()
}
