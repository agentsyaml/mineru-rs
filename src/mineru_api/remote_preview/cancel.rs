use std::sync::atomic::{AtomicBool, Ordering};

pub(super) fn is_cancelled(cancellation: Option<&AtomicBool>) -> bool {
    cancellation.is_some_and(|flag| flag.load(Ordering::Acquire))
}
