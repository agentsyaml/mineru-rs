use super::*;

/// Caps each resident route budget at the aggregate document policy budget.
///
/// A resident budget that was explicitly configured (via `CoreOverrides`) must never be silently
/// reduced by the derivation; that unresolvable inversion is an error. Reducing only the compiled
/// default to the derived policy budget remains the legitimate aggregate derivation.
pub(super) fn apply_document_limits(
    route: &mut OfficialPdfOptions,
    limits: crate::DocumentLimitPolicy,
    core: &super::env::CoreOverrides,
) -> Result<(), DirectError> {
    route.max_encoded_document_bytes = cap_resident(
        route.max_encoded_document_bytes,
        // No CoreOverrides knob owns the resident encoded-document budget; the policy value IS
        // the operator's explicit input, so capping the compiled default is always legitimate.
        false,
        limits.max_encoded_document_bytes,
        "MINERU_MAX_ENCODED_DOCUMENT_BYTES",
    )?;
    route.max_raw_output_bytes = cap_resident(
        route.max_raw_output_bytes,
        core.max_raw_output_bytes.is_some(),
        limits.raw_output_bytes,
        "MINERU_MAX_RAW_OUTPUT_BYTES",
    )?;
    route.max_total_asset_bytes = cap_resident(
        route.max_total_asset_bytes,
        core.max_total_asset_bytes.is_some(),
        limits.asset_total_bytes,
        "MINERU_MAX_TOTAL_ASSET_BYTES",
    )?;
    route.max_staged_text_bytes = cap_resident(
        route.max_staged_text_bytes,
        core.max_staged_text_bytes.is_some(),
        limits.staged_text_bytes,
        "MINERU_MAX_STAGED_TEXT_BYTES",
    )?;
    Ok(())
}

/// Checked aggregate derivation: a budget that cannot be represented on this platform never
/// caps the (already `usize`) resident value; an explicit resident value that the derivation
/// would shrink fails loudly instead of being silently reduced.
fn cap_resident(
    resident: usize,
    resident_explicit: bool,
    budget: u64,
    name: &str,
) -> Result<usize, DirectError> {
    let Ok(budget) = usize::try_from(budget) else {
        return Ok(resident);
    };
    if resident > budget {
        if resident_explicit {
            return Err(err(format!(
                "{name}={resident} exceeds the derived document budget {budget}; raise the output budget or lower {name}"
            )));
        }
        return Ok(budget);
    }
    Ok(resident)
}
