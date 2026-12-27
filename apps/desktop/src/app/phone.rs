//! Phone links (`tel:`), handed to the app that makes calls: FaceTime on a Mac, the one the
//! desktop's settings name elsewhere. Rune opens no phone link that keys in `*` or `#`, as the one
//! that joins a meeting does once the call connects, so Ore asks the system itself
//! ([`SystemDialer`]): Launch Services on a Mac, the shell on Windows, `xdg-open` and its kin on
//! Linux. That may take the system a moment, so it is asked on a worker, and a call no app took is
//! told of. A run on the demo (the scenes, tests, `--demo`) keeps the calls it is asked to place
//! ([`MemoryDialer`]): its numbers are made up, and could ring someone.

use std::sync::{Arc, Mutex, PoisonError};

use ore_core::document::{Destination, Href};

use super::App;
use super::wake::Wake;
use super::workers::Workers;

/// Why a call wasn't placed, when the system had no app to place it.
const NO_APP: &str = "no app on this computer makes calls";

/// The system's side of phone links.
pub(crate) trait Dialer: Send + Sync + 'static {
    /// Hands `number`, a `tel:` link, to the app that makes calls; why not, when it can't. It may
    /// wait on the system: it is asked off the UI thread.
    fn dial(&self, number: &Href) -> Result<(), String>;
}

/// The computer's own app for calls.
pub(crate) struct SystemDialer;

impl Dialer for SystemDialer {
    fn dial(&self, number: &Href) -> Result<(), String> {
        // The system says only that its launcher failed, which here means no app took the link.
        open::that_detached(number.as_str()).map_err(|_| NO_APP.to_owned())
    }
}

/// Calls kept rather than placed; or refused, as on a computer with no app to place them.
#[derive(Clone, Default)]
pub(crate) struct MemoryDialer(Arc<Mutex<Dialled>>);

#[derive(Default)]
struct Dialled {
    numbers: Vec<Href>,
    refusing: bool,
}

impl MemoryDialer {
    /// A computer with no app to place calls.
    #[cfg(test)]
    pub(crate) fn refusing() -> Self {
        Self(Arc::new(Mutex::new(Dialled { numbers: Vec::new(), refusing: true })))
    }

    /// The numbers Ore asked to call, in order.
    #[cfg(test)]
    pub(crate) fn dialled(&self) -> Vec<Href> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).numbers.clone()
    }
}

impl Dialer for MemoryDialer {
    fn dial(&self, number: &Href) -> Result<(), String> {
        let mut dialled = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if dialled.refusing {
            return Err(NO_APP.to_owned());
        }
        dialled.numbers.push(number.clone());
        Ok(())
    }
}

/// Calls on their way to the system, one at a time.
pub(crate) type Phone = Workers<Href, Placed>;

/// What came of the call to `number`: why the system didn't place it, where it didn't.
pub(crate) struct Placed {
    number: Href,
    placed: Result<(), String>,
}

/// Hands calls to `dialer`, waking the window through `wake` once each is placed or not.
pub(crate) fn through(dialer: Arc<dyn Dialer>, wake: Wake) -> Phone {
    Workers::new("ore-phone", 1, wake, move |number: Href| Placed { placed: dialer.dial(&number), number })
}

impl App {
    /// Calls `number`, a phone link, with the computer's app for calls.
    pub(crate) fn call(&mut self, number: &Href) {
        debug_assert_eq!(number.destination(), Destination::Phone);
        if self.phone.ask(number.clone()).is_err() {
            self.tell(format!("Couldn’t call {}: Ore couldn’t start asking.", dialled(number)));
        }
    }

    /// Places calls through `dialer` from now on.
    #[cfg(test)]
    pub(crate) fn dialling_with(mut self, dialer: Arc<dyn Dialer>) -> Self {
        self.phone = through(dialer, self.wake.clone());
        self
    }

    /// Tells of the calls the system didn't place.
    pub(super) fn take_calls(&mut self) {
        for Placed { number, placed } in self.phone.finished().collect::<Vec<_>>() {
            if let Err(why) = placed {
                self.tell(format!("Couldn’t call {}: {why}.", dialled(&number)));
            }
        }
    }
}

/// The number a phone link calls, as its notice names it.
fn dialled(number: &Href) -> &str {
    number.as_str().strip_prefix("tel:").unwrap_or(number.as_str())
}

#[cfg(test)]
mod tests;
