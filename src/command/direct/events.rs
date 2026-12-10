use super::*;

pub(crate) type WarningCallback = Arc<dyn Fn(&str, &str) + Send + Sync + 'static>;

pub(super) fn emit_event(callback: &Option<ProgressCallback>, event: ProgressEvent) {
    if let Some(callback) = callback {
        let _ = catch_unwind(AssertUnwindSafe(|| callback(event)));
    }
}

pub(super) fn emit_warning(callback: &Option<WarningCallback>, source: &str, message: &str) {
    if let Some(callback) = callback {
        let _ = catch_unwind(AssertUnwindSafe(|| callback(source, message)));
    }
}

pub(super) fn cleanup_warning_callback(
    warnings: &Option<WarningCallback>,
) -> Option<crate::official_route::CleanupWarningCallback> {
    warnings.as_ref().map(|warnings| {
        let warnings = Arc::clone(warnings);
        Arc::new(move || {
            emit_warning(
                &Some(Arc::clone(&warnings)),
                "official output cleanup",
                "published output cleanup failed",
            );
        }) as crate::official_route::CleanupWarningCallback
    })
}

pub(super) fn document_events(
    command_events: &Option<super::CommandCallback>,
    events: &Option<ProgressCallback>,
    document_id: usize,
) -> Option<ProgressCallback> {
    command_events
        .as_ref()
        .map(|callback| {
            super::scoped_progress(
                Some(Arc::clone(callback)),
                super::CommandScope::Document(super::DocumentId(document_id)),
            )
        })
        .or_else(|| events.clone())
}
