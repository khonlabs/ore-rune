//! What Ore tells the person over the foot of the window: what a change did, with the way to
//! take it back, and what went wrong.
//!
//! A change's notice closes on its own once it has been up a while, though not while the pointer
//! rests on it or the window is hidden, and the next change's takes its place. A message's being
//! sent is told for as long as it is held, which the app ends; a problem stays until the person
//! closes it. rune-kit's [`ToastStack`] keeps the time. A notice is said where
//! it comes up, a clock at hand or not, and shows from the next poll, which runs before the frame
//! that follows draws.

use ore_core::{Action, MailStore};
use rune_kit::{ToastEffect, ToastEvent, ToastPage, ToastStack};

use super::history::ChangeId;

/// Seconds a change's notice stays up: time to read it and reach for Undo.
pub(crate) const CHANGE_SECS: f64 = 8.0;

/// One thing to tell the person.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Notice {
    /// What a change of the person's did ("Archived"), and that change, to take back.
    Changed { what: String, change: ChangeId },
    /// A message the person sent, held for them to take back: that change.
    Sending { change: ChangeId },
    /// What was done that can't be taken back ("Unsubscribed from Acme"), a sentence.
    Done(String),
    /// What went wrong, a sentence.
    Problem(String),
}

impl Notice {
    /// What it says.
    pub(crate) fn text(&self) -> &str {
        match self {
            Self::Changed { what, .. } => what,
            Self::Sending { .. } => "Sending…",
            Self::Problem(why) | Self::Done(why) => why,
        }
    }

    /// The change it reports, for its Undo to take back.
    pub(crate) fn change(&self) -> Option<ChangeId> {
        match self {
            Self::Changed { change, .. } | Self::Sending { change } => Some(*change),
            Self::Problem(_) | Self::Done(_) => None,
        }
    }

    /// Notices of one kind take each other's place: a change and a problem show at most.
    fn kind(&self) -> &'static str {
        match self {
            Self::Changed { .. } | Self::Sending { .. } | Self::Done(_) => "change",
            Self::Problem(_) => "problem",
        }
    }

    /// How long it stays up; a message sent stays while it is held, and a problem until closed.
    fn secs(&self) -> Option<f64> {
        match self {
            Self::Changed { .. } | Self::Done(_) => Some(CHANGE_SECS),
            Self::Sending { .. } | Self::Problem(_) => None,
        }
    }

    fn reports(&self, change: ChangeId) -> bool {
        self.change() == Some(change)
    }
}

#[derive(Debug, Default)]
pub(crate) struct Notices {
    stack: ToastStack<Notice>,
    /// Said since the last poll: they show from it, timed by its clock.
    said: Vec<Notice>,
}

impl Notices {
    pub(crate) fn say(&mut self, notice: Notice) {
        self.said.push(notice);
    }

    /// The notices showing, oldest first, each with its id.
    pub(crate) fn showing(&self) -> impl Iterator<Item = (u64, &Notice)> {
        self.stack.entries().iter().map(|entry| (entry.id, &entry.options))
    }

    /// Shows what was said since the last poll and closes what is due at `now`. While the window
    /// isn't `visible`, no notice's time runs. True when what shows changed.
    pub(crate) fn poll(&mut self, now: f64, visible: bool) -> bool {
        let page = if visible { ToastPage::Shown } else { ToastPage::Hidden };
        if page != self.stack.page() {
            self.step(ToastEvent::Page { page, now });
        }
        let said = !self.said.is_empty();
        for notice in std::mem::take(&mut self.said) {
            let (key, secs) = (notice.kind().to_owned(), notice.secs());
            self.step(ToastEvent::Shown { key, options: notice, secs, now });
        }
        self.step(ToastEvent::Tick { now }) || said
    }

    /// When the next notice closes on its own, for the window to wake then.
    pub(crate) fn next_due(&self) -> Option<f64> {
        self.stack.next_due()
    }

    /// Closes notice `id`.
    pub(crate) fn dismiss(&mut self, id: u64, now: f64) {
        self.step(ToastEvent::Dismissed { id: Some(id), now });
    }

    /// Closes the notice reporting `change`, showing or about to: the change was taken back.
    pub(crate) fn withdraw(&mut self, change: ChangeId, now: f64) {
        self.said.retain(|notice| !notice.reports(change));
        let reporting: Vec<u64> =
            self.showing().filter(|(_, notice)| notice.reports(change)).map(|(id, _)| id).collect();
        for id in reporting {
            self.dismiss(id, now);
        }
    }

    /// The pointer came onto the notices (`over`) or left them: their time stands still while it
    /// rests there.
    pub(crate) fn hover(&mut self, over: bool, now: f64) {
        self.step(if over { ToastEvent::PointerOver { now } } else { ToastEvent::PointerLeft { now } });
    }

    /// Moves the stack on by `event`. True when a notice closed on its own.
    fn step(&mut self, event: ToastEvent<Notice>) -> bool {
        let mut closed = false;
        for effect in self.stack.step(event) {
            match effect {
                ToastEffect::Closed(_) => closed = true,
                // A change's notice shown again in place says so by its text and its fresh time.
                ToastEffect::Pulse(_) => {}
                // The window wakes when `next_due` says, read after every poll.
                ToastEffect::WakeAt(_) => {}
            }
        }
        closed
    }
}

/// What `action` did to `count` messages, as its notice says it: "Archived", "Moved 3 messages
/// to Trash", "Snoozed until Mon 14 Dec, 08:00", "Muted". `None` for what shows where it happened (read,
/// flagged, labelled) and for what can't be taken back.
pub(crate) fn what_changed(store: &MailStore, action: &Action, count: usize) -> Option<String> {
    let to = match action {
        Action::Archive if count == 1 => return Some("Archived".to_owned()),
        Action::Archive => return Some(format!("Archived {count} messages")),
        Action::Snooze { until } => {
            let until = ore_ui::format::coming(*until, ore_ui::format::now());
            return Some(if count == 1 {
                format!("Snoozed until {until}")
            } else {
                format!("Snoozed {count} messages until {until}")
            });
        }
        // A conversation is muted whole, however many of its messages there are.
        Action::Mute(true) => return Some("Muted".to_owned()),
        Action::Mute(false) => return Some("Unmuted".to_owned()),
        Action::Trash => "Trash",
        Action::MarkJunk => "Junk",
        Action::MoveToInbox => "Inbox",
        Action::Move { to, .. } => store.mailbox(*to)?.title(),
        Action::MarkRead(_)
        | Action::Flag(_)
        | Action::MarkImportant(_)
        | Action::Labels { .. }
        | Action::DeleteForever => return None,
    };
    Some(if count == 1 { format!("Moved to {to}") } else { format!("Moved {count} messages to {to}") })
}

#[cfg(test)]
mod tests;
