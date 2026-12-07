//! Phone links (`tel:`), handed to the app that makes calls: FaceTime on a Mac, the one the
//! desktop's settings name elsewhere. Rune opens web and mail links alone, so Ore asks the system
//! itself ([`SystemDialer`]): Launch Services on a Mac, the shell on Windows, `xdg-open` and its
//! kin on Linux. That may take the system a moment, so it is asked on a worker, and a call no app
//! took is told of. A run on the demo (the scenes, tests, `--demo`) keeps the calls it is asked to
//! place ([`MemoryDialer`]): its numbers are made up, and could ring someone.

use std::ops::ControlFlow;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, PoisonError};

use ore_core::document::{Destination, Href};

use super::App;
use super::wake::Wake;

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

/// A call the system didn't place, and why.
struct Unplaced {
    number: Href,
    why: String,
}

/// The window's side of phone links: calls go to a worker, and what came of each comes back.
pub(crate) struct Phone {
    /// Where calls go; why there is nowhere, when no worker started.
    calls: Result<Sender<Href>, String>,
    /// What came of each call: `None` once placed.
    answers: Receiver<Option<Unplaced>>,
    /// How many calls the system has yet to answer.
    dialling: usize,
}

impl Phone {
    /// Hands calls to `dialer` from now on, on a worker that wakes the window through `wake` once
    /// each is placed or not.
    pub(crate) fn start(dialer: Arc<dyn Dialer>, wake: Wake) -> Self {
        let (calls, inbox) = mpsc::channel();
        let (answer, answers) = mpsc::channel();
        let worker = move |number: Href| {
            let unplaced = dialer.dial(&number).err().map(|why| Unplaced { number, why });
            // Sending fails only once the window has gone, and with it anyone to tell.
            if answer.send(unplaced).is_err() {
                return ControlFlow::Break(());
            }
            wake.wake();
            ControlFlow::Continue(())
        };
        let calls = match rune::task::serve("ore-phone", inbox, worker) {
            Ok(()) => Ok(calls),
            Err(err) => Err(format!("Ore couldn’t start the thread that places calls: {err}")),
        };
        Self { calls, answers, dialling: 0 }
    }

    /// Whether the system has answered every call asked of it.
    pub(crate) fn is_settled(&self) -> bool {
        self.dialling == 0
    }

    /// Asks the system to call `number`; why it can't be asked, when there is no worker to ask.
    fn call(&mut self, number: Href) -> Result<(), String> {
        let calls = self.calls.as_ref().map_err(Clone::clone)?;
        // The worker goes only with the window.
        if calls.send(number).is_ok() {
            self.dialling += 1;
        }
        Ok(())
    }

    /// The calls the system didn't place since the last look.
    fn take_unplaced(&mut self) -> Vec<Unplaced> {
        let answers: Vec<Option<Unplaced>> = self.answers.try_iter().collect();
        self.dialling -= answers.len();
        answers.into_iter().flatten().collect()
    }
}

impl App {
    /// Calls `number`, a phone link, with the computer's app for calls.
    pub(crate) fn call(&mut self, number: &Href) {
        debug_assert_eq!(number.destination(), Destination::Phone);
        if let Err(why) = self.phone.call(number.clone()) {
            self.tell(format!("Couldn’t call {}: {why}.", dialled(number)));
        }
    }

    /// Places calls through `dialer` from now on.
    #[cfg(test)]
    pub(crate) fn dialling_with(mut self, dialer: Arc<dyn Dialer>) -> Self {
        self.phone = Phone::start(dialer, self.wake.clone());
        self
    }

    /// Tells of the calls the system didn't place.
    pub(super) fn take_calls(&mut self) {
        for Unplaced { number, why } in self.phone.take_unplaced() {
            self.tell(format!("Couldn’t call {}: {why}.", dialled(&number)));
        }
    }
}

/// The number a phone link calls, as its notice names it.
fn dialled(number: &Href) -> &str {
    number.as_str().strip_prefix("tel:").unwrap_or(number.as_str())
}

#[cfg(test)]
mod tests;
