//! Waking the window from other threads.

use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock, PoisonError};

use rune::Waker;
use rune::time::Instant;

/// Wakes the window from another thread once the window has handed over its waker. Work can
/// start before then: until then it is the frames already coming that see what it finished.
#[derive(Clone, Default)]
pub(crate) struct Wake(Arc<Shared>);

#[derive(Default)]
struct Shared {
    waker: OnceLock<Waker>,
    /// How many times the window was woken, and what a closing window waits on for the next.
    calls: Mutex<u64>,
    called: Condvar,
}

impl Wake {
    /// The window's waker. Only the first counts: a window keeps its waker.
    pub(crate) fn set(&self, waker: Waker) {
        self.0.waker.get_or_init(|| waker);
    }

    pub(crate) fn wake(&self) {
        *self.count() += 1;
        self.0.called.notify_all();
        if let Some(waker) = self.0.waker.get() {
            waker();
        }
    }

    /// How many times the window was woken so far.
    pub(crate) fn calls(&self) -> u64 {
        *self.count()
    }

    /// Waits until the window is woken again after the first `calls` times, or `deadline`. Whether it
    /// was. For the window closing, which draws no more frames to see what its workers finish in.
    pub(crate) fn wait_past(&self, calls: u64, deadline: Instant) -> bool {
        let left = deadline.saturating_duration_since(rune::time::now());
        let waited = self.0.called.wait_timeout_while(self.count(), left, |count| *count <= calls);
        let (count, _) = waited.unwrap_or_else(PoisonError::into_inner);
        *count > calls
    }

    /// The count, whole whatever became of who held it: each change to it is a single step.
    fn count(&self) -> MutexGuard<'_, u64> {
        self.0.calls.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// This, as a waker to hand to Rune's own workers.
    pub(crate) fn waker(&self) -> Waker {
        let wake = self.clone();
        Arc::new(move || wake.wake())
    }

    /// This, as the waker of a future the window polls: the window looks again once it is ready.
    pub(crate) fn task_waker(&self) -> std::task::Waker {
        std::task::Waker::from(Arc::new(Window(self.clone())))
    }
}

/// Wakes the window for a future.
struct Window(Wake);

impl std::task::Wake for Window {
    fn wake(self: Arc<Self>) {
        self.0.wake();
    }

    fn wake_by_ref(self: &Arc<Self>) {
        self.0.wake();
    }
}

#[cfg(test)]
mod tests;
