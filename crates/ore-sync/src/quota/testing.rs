//! (Tests only.) A clock that moves only when it is waited on or told time passed, and that says
//! how long each wait was.

use std::sync::{Arc, Mutex};

use jiff::{SignedDuration, Timestamp};

use super::Timer;

pub(crate) struct Stopwatch {
    now: Mutex<Timestamp>,
    waits: Mutex<Vec<SignedDuration>>,
}

impl Stopwatch {
    /// A stopwatch reading a whole second.
    pub fn new() -> Arc<Self> {
        Self::reading(Timestamp::from_second(1_800_000_000).unwrap())
    }

    pub fn reading(now: Timestamp) -> Arc<Self> {
        Arc::new(Self { now: Mutex::new(now), waits: Mutex::default() })
    }

    /// `how_long` passes without anything waiting it out.
    pub fn pass(&self, how_long: SignedDuration) {
        *self.now.lock().unwrap() += how_long;
    }

    /// How long each wait was, in order.
    pub fn waits(&self) -> Vec<SignedDuration> {
        self.waits.lock().unwrap().clone()
    }
}

impl Timer for Stopwatch {
    fn now(&self) -> Timestamp {
        *self.now.lock().unwrap()
    }

    fn wait(&self, how_long: SignedDuration) {
        self.waits.lock().unwrap().push(how_long);
        self.pass(how_long);
    }
}
