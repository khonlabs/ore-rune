//! Which app opens email links, for Settings › General: the system is asked on a worker, since
//! its answer may take a moment, and asked to make it Ore through Rune, whose answer the window
//! polls. The system's side is [`EmailLinks`]: Launch Services on a Mac, where Ore offers the
//! row; nowhere else, where Rune can't say which app opens them, or make it Ore for certain.

#[cfg(target_os = "macos")]
mod macos;

use std::future::Future;
use std::ops::ControlFlow;
use std::pin::Pin;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, PoisonError};
use std::task::{Context, Poll};

use ore_feature_settings::{Handler, MailApp, MailAppEffect, MailAppEvent, Page};
use rune::{Tx, UrlSchemeError};

use super::App;
use super::wake::Wake;

#[cfg(target_os = "macos")]
pub(crate) use macos::LaunchServices;

/// The system's answer to Ore's asking to open email links.
pub(crate) type Claim = Pin<Box<dyn Future<Output = Result<(), UrlSchemeError>> + Send>>;

/// The system's side of email links.
pub(crate) trait EmailLinks: Send + Sync + 'static {
    /// The app that opens them. It may wait on the system: it is asked off the UI thread.
    fn opened_by(&self) -> Handler;
    /// Asks the system to make Ore the app that opens them.
    fn claim(&self) -> Claim;
}

/// A system for the scenes and tests: Mail opens email links until Ore asks, which it grants.
pub(crate) struct DemoLinks(Mutex<Handler>);

impl Default for DemoLinks {
    fn default() -> Self {
        Self(Mutex::new(Handler::Other("Mail".to_owned())))
    }
}

impl EmailLinks for DemoLinks {
    fn opened_by(&self) -> Handler {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    fn claim(&self) -> Claim {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = Handler::Ore;
        Box::pin(std::future::ready(Ok(())))
    }
}

/// What Ore knows of which app opens email links, kept up to date with the system.
pub(crate) struct DefaultMailApp {
    record: MailApp,
    links: Arc<dyn EmailLinks>,
    /// Where lookups go, to the worker.
    lookups: Sender<()>,
    /// Its answers.
    found: Receiver<Handler>,
    /// How many lookups it has yet to answer.
    looking: usize,
    /// The system's answer to Ore's asking, while it is on its way.
    claim: Option<Claim>,
    wake: Wake,
}

impl DefaultMailApp {
    /// Asks `links` from now on, on a worker of its own; `None` when it can't start, and the row
    /// is left out.
    pub(crate) fn start(links: Arc<dyn EmailLinks>, wake: Wake) -> Option<Self> {
        let (lookups, inbox) = mpsc::channel();
        let (finds, found) = mpsc::channel();
        let (asked, waking) = (links.clone(), wake.clone());
        rune::task::serve("ore-mail-app", inbox, move |()| {
            // Sending fails only once the window has gone, and with it anyone to tell.
            match finds.send(asked.opened_by()) {
                Ok(()) => {
                    waking.wake();
                    ControlFlow::Continue(())
                }
                Err(_) => ControlFlow::Break(()),
            }
        })
        .ok()?;
        Some(Self { record: MailApp::default(), links, lookups, found, looking: 0, claim: None, wake })
    }

    pub(crate) fn record(&self) -> &MailApp {
        &self.record
    }

    /// Whether every answer asked of the system has come.
    pub(crate) fn is_settled(&self) -> bool {
        self.looking == 0 && self.claim.is_none()
    }

    /// Takes in `event`, and does what it calls for.
    pub(crate) fn step(&mut self, event: MailAppEvent) {
        match self.record.step(event) {
            MailAppEffect::None => {}
            MailAppEffect::LookUp => {
                // The worker goes only with the window.
                if self.lookups.send(()).is_ok() {
                    self.looking += 1;
                }
            }
            MailAppEffect::Claim => self.claim = Some(self.links.claim()),
        }
    }

    /// Takes in the answers come since the last look, and whether the row is `seen`. True when
    /// what the row shows changed.
    pub(crate) fn poll(&mut self, seen: bool) -> bool {
        let mut changed = false;
        while let Ok(handler) = self.found.try_recv() {
            self.looking -= 1;
            self.step(MailAppEvent::Found(handler));
            changed = true;
        }
        if let Some(answer) = self.take_answer() {
            self.step(MailAppEvent::Answered(answer));
            changed = true;
        }
        self.step(MailAppEvent::Seen(seen));
        changed
    }

    /// The system's answer to Ore's asking, once it has come; until then, the window is woken
    /// when it does.
    fn take_answer(&mut self) -> Option<Result<(), UrlSchemeError>> {
        let claim = self.claim.as_mut()?;
        let waker = self.wake.task_waker();
        let Poll::Ready(answer) = claim.as_mut().poll(&mut Context::from_waker(&waker)) else { return None };
        self.claim = None;
        Some(answer)
    }
}

impl App {
    /// Offers the row in Settings › General, asking `links` which app opens email links.
    pub(crate) fn offer_mail_app(&mut self, links: Arc<dyn EmailLinks>) {
        self.mail_app = DefaultMailApp::start(links, self.wake.clone());
    }

    /// Asks the system to make Ore the app that opens email links, as the row's button does.
    pub(crate) fn make_default_mail_app(&mut self) {
        if let Some(mail_app) = &mut self.mail_app {
            mail_app.step(MailAppEvent::Ask);
        }
    }

    /// Brings the row up to date with the system while General shows it. True when what it shows
    /// changed.
    pub(crate) fn follow_mail_app(&mut self) -> bool {
        let seen = self.settings.page() == Some(Page::General);
        self.mail_app.as_mut().is_some_and(|mail_app| mail_app.poll(seen))
    }

    /// The window came to the front, `focused`, or left it: back, the person may have picked
    /// another app to open email links meanwhile.
    pub(crate) fn focus(&mut self, focused: bool, _: &mut Tx) {
        if let Some(mail_app) = self.mail_app.as_mut().filter(|_| focused) {
            mail_app.step(MailAppEvent::Returned);
        }
    }
}

#[cfg(test)]
mod tests;
