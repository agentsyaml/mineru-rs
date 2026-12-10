use std::sync::atomic::{AtomicU64, Ordering};

use crate::{VlmError, VlmResult};

use super::errors::{limit, transport};

/// Shared, monotonic byte allowance for one official document.
#[derive(Debug)]
pub(crate) struct ByteBudget {
    cap: u64,
    used: AtomicU64,
}

impl ByteBudget {
    pub(crate) fn new(cap: u64) -> Self {
        Self {
            cap,
            used: AtomicU64::new(0),
        }
    }

    #[cfg(test)]
    pub(crate) fn remaining(&self) -> u64 {
        self.cap.saturating_sub(self.used.load(Ordering::Acquire))
    }

    pub(crate) fn charge(&self, bytes: u64, resource: &'static str) -> VlmResult<()> {
        let result = self
            .used
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |used| {
                used.checked_add(bytes).filter(|total| *total <= self.cap)
            });
        result.map(|_| ()).map_err(|used| VlmError::LimitExceeded {
            resource,
            limit: self.cap,
            actual: used.saturating_add(bytes),
        })
    }
}

pub(super) async fn read_limited(
    mut r: reqwest::Response,
    cap: usize,
    resource: &'static str,
) -> VlmResult<Vec<u8>> {
    if r.content_length().is_some_and(|n| n > cap as u64) {
        return Err(VlmError::LimitExceeded {
            resource,
            limit: cap as u64,
            actual: r.content_length().unwrap_or(0),
        });
    }
    let mut out = Vec::new();
    while let Some(c) = r.chunk().await.map_err(|e| transport("response", &e))? {
        let actual = out.len().saturating_add(c.len());
        if actual > cap {
            return Err(limit(resource, cap, actual));
        }
        out.extend_from_slice(&c)
    }
    Ok(out)
}
pub(super) async fn read_limited_budgeted(
    mut r: reqwest::Response,
    cap: usize,
    resource: &'static str,
    budget: Option<&ByteBudget>,
) -> VlmResult<Vec<u8>> {
    if r.content_length().is_some_and(|n| n > cap as u64) {
        return Err(VlmError::LimitExceeded {
            resource,
            limit: cap as u64,
            actual: r.content_length().unwrap_or(0),
        });
    }
    let mut out = Vec::new();
    while let Some(chunk) = r.chunk().await.map_err(|e| transport("response", &e))? {
        let actual = out.len().saturating_add(chunk.len());
        if actual > cap {
            return Err(limit(resource, cap, actual));
        }
        if let Some(budget) = budget {
            budget.charge(chunk.len() as u64, resource)?;
        }
        out.extend_from_slice(&chunk);
    }
    Ok(out)
}
