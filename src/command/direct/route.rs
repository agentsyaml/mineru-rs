use super::*;

/// Resolves the strict core policy (compiled default -> frozen environment -> CLI). The formula,
/// table, and image-analysis booleans resolve through `CoreOverrides`; the legacy `--no-*` flags
/// force their values only when the owning surface actually provided them.
pub(super) fn resolved_route(
    options: &DirectOptions,
    env: &super::Environment,
    overrides: &super::RunOverrides,
) -> Result<super::env::ResolvedCore, DirectError> {
    let mut resolved = if options.local_backend {
        super::env::resolve_core(
            |name| {
                (!super::local_vlm_environment_name(name))
                    .then(|| env.os(name))
                    .flatten()
            },
            &super::local_core_overrides(&overrides.core),
        )
    } else {
        super::env::resolve_core(|name| env.os(name), &overrides.core)
    }
    .map_err(err)?;
    resolved.route.start_page = options.page_start.unwrap_or(0);
    resolved.route.end_page = options.page_end;
    if let Some(no_formula) = options.no_formula {
        resolved.route.formula_enable = !no_formula;
    }
    if let Some(no_table) = options.no_table {
        resolved.route.table_enable = !no_table;
    }
    if let Some(no_image_analysis) = options.no_image_analysis {
        resolved.route.image_analysis = !no_image_analysis;
    }
    Ok(resolved)
}
