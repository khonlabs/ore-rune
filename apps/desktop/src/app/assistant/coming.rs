//! An answer on its way: what the worker hearing it and the window showing it share.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, PoisonError};

/// One answer, between the worker that hears it written and the window.
#[derive(Debug, Default)]
pub(crate) struct Coming {
    /// What the model wrote since the window last looked.
    written: Mutex<String>,
    /// Whether the person stopped waiting for it.
    stopped: AtomicBool,
}

impl Coming {
    /// The model wrote `more`.
    pub(crate) fn wrote(&self, more: &str) {
        self.written.lock().unwrap_or_else(PoisonError::into_inner).push_str(more);
    }

    /// What the model wrote since the last look.
    pub(crate) fn take(&self) -> String {
        std::mem::take(&mut *self.written.lock().unwrap_or_else(PoisonError::into_inner))
    }

    /// The person no longer waits: the worker leaves the answer off where it is.
    pub(crate) fn stop(&self) {
        self.stopped.store(true, Ordering::Relaxed);
    }

    pub(crate) fn is_stopped(&self) -> bool {
        self.stopped.load(Ordering::Relaxed)
    }
}
