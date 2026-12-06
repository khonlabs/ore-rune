//! Waking the window from other threads.

use std::sync::{Arc, OnceLock};

use rune::Waker;

/// Wakes the window from another thread once the window has handed over its waker. Work can
/// start before then: until then it is the frames already coming that see what it finished.
#[derive(Clone, Default)]
pub(crate) struct Wake(Arc<OnceLock<Waker>>);

impl Wake {
    /// The window's waker. Only the first counts: a window keeps its waker.
    pub(crate) fn set(&self, waker: Waker) {
        self.0.get_or_init(|| waker);
    }

    pub(crate) fn wake(&self) {
        if let Some(waker) = self.0.get() {
            waker();
        }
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
