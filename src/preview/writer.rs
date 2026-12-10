use crate::Error;
use std::io::{self, Write};

pub(in crate::preview) fn limit_or_pdf(e: io::Error, limit: usize, actual: usize) -> Error {
    if actual > limit {
        Error::LimitExceeded {
            resource: "total asset bytes",
            limit: limit as u64,
            actual: actual as u64,
        }
    } else {
        Error::Pdf(format!("cannot serialize layout preview: {e}"))
    }
}

pub(in crate::preview) fn overflow(limit: usize, actual: usize) -> Error {
    Error::LimitExceeded {
        resource: "total asset bytes",
        limit: limit as u64,
        actual: actual as u64,
    }
}
pub(in crate::preview) struct CappedWriter {
    data: Vec<u8>,
    pub(in crate::preview) limit: usize,
    attempted: usize,
}
impl CappedWriter {
    pub(in crate::preview) fn new(limit: usize) -> Self {
        Self {
            data: Vec::new(),
            limit,
            attempted: 0,
        }
    }
    pub(in crate::preview) fn actual(&self) -> usize {
        self.attempted
    }
    pub(in crate::preview) fn into_inner(self) -> Vec<u8> {
        self.data
    }
}
impl Write for CappedWriter {
    fn write(&mut self, b: &[u8]) -> io::Result<usize> {
        self.attempted = self.attempted.saturating_add(b.len());
        let next = self
            .data
            .len()
            .checked_add(b.len())
            .ok_or_else(|| io::Error::other("limit"))?;
        if next > self.limit {
            return Err(io::Error::other("limit"));
        }
        self.data.extend_from_slice(b);
        Ok(b.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}
