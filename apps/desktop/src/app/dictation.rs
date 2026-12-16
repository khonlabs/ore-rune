//! Speaking into home's field. The system listens and types what it hears where the keyboard is:
//! Ore only starts it, once the field has the keyboard, and never has the microphone itself. The
//! system's side is [`StartsDictation`]: a Mac's, where Ore can start it. Elsewhere the page says
//! how the person does ([`home::explain_dictation`]).

#[cfg(target_os = "macos")]
mod macos;

use std::sync::Arc;
use std::time::Duration;

use ore_feature_home as home;
use rune::Tx;

use super::App;

#[cfg(target_os = "macos")]
pub(crate) use macos::EditMenu;

/// A system that takes dictation and lets Ore start it.
pub(crate) trait StartsDictation: Send + Sync + 'static {
    /// Starts it, for what has the keyboard. False when it can't.
    fn start(&self) -> bool;
}

/// Where starting the system's dictation stands.
#[derive(Clone, Default)]
pub(crate) enum Dictation {
    /// The person starts it: the system doesn't let Ore.
    #[default]
    Theirs,
    Ready(Arc<dyn StartsDictation>),
    /// Asked for, and waiting for the field to have the keyboard.
    Asked(Arc<dyn StartsDictation>),
}

impl App {
    /// Starts dictation through `system` from now on. No system but a Mac's lets Ore.
    #[cfg(any(target_os = "macos", test))]
    pub(crate) fn offer_dictation(&mut self, system: Arc<dyn StartsDictation>) {
        self.dictation = Dictation::Ready(system);
    }

    /// Starts dictation once home's field has the keyboard. False where Ore can't.
    pub(crate) fn dictate(&mut self) -> bool {
        match std::mem::take(&mut self.dictation) {
            Dictation::Theirs => false,
            Dictation::Ready(system) | Dictation::Asked(system) => {
                self.dictation = Dictation::Asked(system);
                true
            }
        }
    }

    /// Starts the dictation asked for, if the field it is for has the keyboard by now. True when
    /// the page changed: it says how to start it, as Ore couldn't.
    pub(crate) fn start_dictation(&mut self, tx: &mut Tx) -> bool {
        let Dictation::Asked(system) = &self.dictation else { return false };
        let system = system.clone();
        if tx.focus_within(home::FIELD) {
            let started = system.start();
            self.dictation = Dictation::Ready(system);
            if !started {
                home::explain_dictation(self);
            }
            return !started;
        }
        if home::wants_keyboard(self) {
            // The field takes it in the frame this pass is for.
            tx.wake_after(Duration::ZERO);
        } else {
            self.dictation = Dictation::Ready(system);
        }
        false
    }
}

#[cfg(test)]
mod tests;
