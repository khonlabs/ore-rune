//! (Tests only.) A timer that runs only when it is waited on or told time passed, and that says how
//! long each wait was.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use super::Timer;

#[derive(Default)]
pub(crate) struct Stopwatch {
    elapsed: Mutex<Duration>,
    waits: Mutex<Vec<Duration>>,
}

impl Stopwatch {
    pub fn new() -> Arc<Self> {
        Arc::default()
    }

    /// `how_long` passes without anything waiting it out.
    pub fn pass(&self, how_long: Duration) {
        *self.elapsed.lock().unwrap() += how_long;
    }

    /// How long each wait was, in order.
    pub fn waits(&self) -> Vec<Duration> {
        self.waits.lock().unwrap().clone()
    }
}

impl Timer for Stopwatch {
    fn elapsed(&self) -> Duration {
        *self.elapsed.lock().unwrap()
    }

    fn wait(&self, how_long: Duration) {
        self.waits.lock().unwrap().push(how_long);
        self.pass(how_long);
    }
}
