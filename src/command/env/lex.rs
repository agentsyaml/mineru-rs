use crate::ConcurrencyModel;
use std::{ffi::OsString, time::Duration};

/// Strict unsigned decimal lexer: rejects signs, empty input, embedded separators without a
/// preceding digit, and u64 overflow.
pub(crate) fn strict_decimal(value: &OsString, name: &str) -> Result<u64, String> {
    let value = value
        .to_str()
        .ok_or_else(|| format!("{name} must be unsigned decimal"))?;
    let value = value.trim();
    if value.is_empty() || value.starts_with('+') || value.starts_with('-') {
        return Err(format!("{name} must be unsigned decimal"));
    }
    let mut number = 0u64;
    let mut previous_digit = false;
    for byte in value.bytes() {
        match byte {
            b'0'..=b'9' => {
                number = number
                    .checked_mul(10)
                    .and_then(|value| value.checked_add((byte - b'0') as u64))
                    .ok_or_else(|| format!("{name} overflows u64"))?;
                previous_digit = true;
            }
            b'_' if previous_digit => previous_digit = false,
            _ => return Err(format!("{name} must be unsigned decimal")),
        }
    }
    if !previous_digit {
        return Err(format!("{name} must be unsigned decimal"));
    }
    Ok(number)
}

pub(crate) fn positive_usize(value: Option<OsString>, name: &str) -> Result<Option<usize>, String> {
    let Some(value) = value else { return Ok(None) };
    let number = strict_decimal(&value, name)?;
    if number == 0 {
        return Err(format!("{name} must be greater than zero"));
    }
    usize::try_from(number)
        .map(Some)
        .map_err(|_| format!("{name} exceeds platform usize maximum"))
}

/// Strict boolean lexer: case-insensitive `true`/`false` (trimmed). Every other value,
/// including empty, `1`, `yes`, `on`, or non-UTF-8, fails rather than silently becoming false.
pub(crate) fn strict_bool(value: Option<OsString>, name: &str) -> Result<Option<bool>, String> {
    let Some(value) = value else { return Ok(None) };
    let text = value
        .to_str()
        .ok_or_else(|| format!("{name} must be true or false"))?
        .trim();
    match text.to_ascii_lowercase().as_str() {
        "true" => Ok(Some(true)),
        "false" => Ok(Some(false)),
        _ => Err(format!("{name} must be true or false")),
    }
}

/// Strict concurrency-model lexer: case-insensitive `classic`/`two-phase` (trimmed). Every other
/// value, including empty, `1`, or non-UTF-8, fails rather than silently falling back.
pub(crate) fn parse_model(
    value: Option<OsString>,
    name: &str,
) -> Result<Option<ConcurrencyModel>, String> {
    let Some(value) = value else { return Ok(None) };
    let text = value
        .to_str()
        .ok_or_else(|| format!("{name} must be classic or two-phase"))?
        .trim();
    match text.to_ascii_lowercase().as_str() {
        "classic" => Ok(Some(ConcurrencyModel::Classic)),
        "two-phase" => Ok(Some(ConcurrencyModel::TwoPhase)),
        _ => Err(format!("{name} must be classic or two-phase")),
    }
}

pub(crate) fn nonnegative_usize(
    value: Option<OsString>,
    name: &str,
) -> Result<Option<usize>, String> {
    let Some(value) = value else { return Ok(None) };
    let number = strict_decimal(&value, name)?;
    usize::try_from(number)
        .map(Some)
        .map_err(|_| format!("{name} exceeds platform usize maximum"))
}

pub(crate) fn positive_u64(value: Option<OsString>, name: &str) -> Result<Option<u64>, String> {
    let Some(value) = value else { return Ok(None) };
    let number = strict_decimal(&value, name)?;
    if number == 0 {
        return Err(format!("{name} must be greater than zero"));
    }
    Ok(Some(number))
}

pub(crate) fn positive_u32(value: Option<OsString>, name: &str) -> Result<Option<u32>, String> {
    let Some(value) = value else { return Ok(None) };
    let number = strict_decimal(&value, name)?;
    if number == 0 {
        return Err(format!("{name} must be greater than zero"));
    }
    u32::try_from(number)
        .map(Some)
        .map_err(|_| format!("{name} exceeds the platform process-limit maximum"))
}

pub(crate) fn positive_seconds(
    value: Option<OsString>,
    name: &str,
) -> Result<Option<Duration>, String> {
    let Some(value) = value else { return Ok(None) };
    let number = strict_decimal(&value, name)?;
    if number == 0 {
        return Err(format!("{name} must be greater than zero"));
    }
    Ok(Some(Duration::from_secs(number)))
}

pub(crate) fn finite_nonnegative_f32(
    value: Option<OsString>,
    name: &str,
) -> Result<Option<f32>, String> {
    let Some(value) = value else { return Ok(None) };
    let text = value
        .to_str()
        .ok_or_else(|| format!("{name} must be a finite non-negative decimal"))?;
    let number: f32 = text
        .trim()
        .parse()
        .map_err(|_| format!("{name} must be a finite non-negative decimal"))?;
    if !number.is_finite() || number < 0.0 {
        return Err(format!("{name} must be a finite non-negative decimal"));
    }
    Ok(Some(number))
}

/// Opt-in boolean grammar for the temperature retry knob. `1` is accepted because this setting is
/// commonly enabled from container environments; `0`, `true`, and `false` remain explicit.
pub(super) fn temperature_retry_bool(
    value: Option<OsString>,
    name: &str,
) -> Result<Option<bool>, String> {
    let Some(value) = value else { return Ok(None) };
    let text = value
        .to_str()
        .ok_or_else(|| format!("{name} must be 0, 1, true, or false"))?
        .trim()
        .to_ascii_lowercase();
    match text.as_str() {
        "1" | "true" => Ok(Some(true)),
        "0" | "false" => Ok(Some(false)),
        _ => Err(format!("{name} must be 0, 1, true, or false")),
    }
}
