use crate::{Asset, VlmError, VlmResult};
use std::path::{Path, PathBuf};

pub(super) fn validate_asset(asset: &Asset, stem: &str) -> VlmResult<PathBuf> {
    let path = &asset.relative_path;
    let Some(text) = path.to_str() else {
        return invalid("official assets must have unique normalized images/... paths");
    };
    let reserved = [
        format!("{stem}_middle.json"),
        format!("{stem}_model.json"),
        format!("{stem}_content_list.json"),
        format!("{stem}_content_list_v2.json"),
        format!("{stem}.md"),
        format!("{stem}_layout.pdf"),
    ];
    if !portable_asset_path(text) || reserved.iter().any(|name| text.eq_ignore_ascii_case(name)) {
        return invalid("official assets must have unique normalized images/... paths");
    }
    Ok(path.clone())
}
/// Canonical portable output directory name shared by route preflight and publication.
pub fn canonical_stem(value: &str) -> VlmResult<String> {
    let stem = crate::vlm_types::sanitize_stem(value);
    // Windows silently strips trailing dots/spaces from names, which would let a
    // published `foo.` directory alias `foo`; trim them so the stem is portable.
    // Empty and dot-only stems collapse to the generic document name.
    let stem = stem.trim_end_matches(['.', ' ']);
    let stem = if stem.is_empty() {
        "document".to_owned()
    } else {
        stem.to_owned()
    };
    if portable_name(&stem) && !windows_device_name(&stem) {
        Ok(stem)
    } else {
        invalid("official output stem is not portable")
    }
}

fn portable_asset_path(path: &str) -> bool {
    !path.is_empty()
        && !Path::new(path).is_absolute()
        && !path.contains('\\')
        && path.split('/').count() > 1
        && path.split('/').next() == Some("images")
        && path.split('/').all(portable_name)
}

fn portable_name(name: &str) -> bool {
    !name.is_empty()
        && !name.ends_with(['.', ' '])
        && name.chars().all(crate::vlm_types::is_safe_stem_char)
        && !windows_device_name(name)
}

fn windows_device_name(name: &str) -> bool {
    let base = name.split('.').next().unwrap_or_default();
    base.eq_ignore_ascii_case("con")
        || base.eq_ignore_ascii_case("prn")
        || base.eq_ignore_ascii_case("aux")
        || base.eq_ignore_ascii_case("nul")
        || (base.len() == 4
            && (base[..3].eq_ignore_ascii_case("com") || base[..3].eq_ignore_ascii_case("lpt"))
            && matches!(base.as_bytes()[3], b'1'..=b'9'))
}
pub(super) fn invalid<T>(message: &str) -> VlmResult<T> {
    Err(VlmError::Protocol {
        operation: "official output validation",
        message: message.into(),
    })
}
pub(super) fn io(error: std::io::Error) -> VlmError {
    VlmError::Io {
        operation: "official output",
        message: error.to_string(),
    }
}
