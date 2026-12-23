//! What Ore tells the person over the foot of the window: what a change did, with the way to
//! take it back, and what went wrong.
//!
//! A change's notice closes on its own once it has been up a while, though not while the pointer
//! rests on it or the window is hidden, and the next change's takes its place. A message's being
//! sent is told for as long as it is held, which the app ends; a problem stays until the person
//! closes it, and those that come up together are told of as one; a file that came late stays until
//! they open it or close it. rune-kit's [`ToastStack`] keeps the time. A notice is said where it
//! comes up, a clock at hand or not, and shows from the next poll, which runs before the frame that
//! follows draws.

use std::borrow::Cow;
use std::path::PathBuf;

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
    /// A file the person asked to open or print, named `name`, came once they had gone on to
    /// something else ("“Plan.pdf” is ready"): it opens from here, at `path`.
    Ready { what: String, name: String, path: PathBuf },
    /// What went wrong, a sentence.
    Problem(String),
}

impl Notice {
    /// Says the file named `name`, at `path`, is ready to open.
    pub(crate) fn ready(name: String, path: PathBuf) -> Self {
        Self::Ready { what: format!("“{name}” is ready"), name, path }
    }

    /// What it says.
    pub(crate) fn text(&self) -> &str {
        match self {
            Self::Changed { what, .. } | Self::Ready { what, .. } => what,
            Self::Sending { .. } => "Sending…",
            Self::Problem(why) | Self::Done(why) => why,
        }
    }

    /// The change it reports, for its Undo to take back.
    pub(crate) fn change(&self) -> Option<ChangeId> {
        match self {
            Self::Changed { change, .. } | Self::Sending { change } => Some(*change),
            Self::Problem(_) | Self::Done(_) | Self::Ready { .. } => None,
        }
    }

    /// Notices of one kind take each other's place: a change and a problem show at most, and one for
    /// each file that is ready.
    fn kind(&self) -> Cow<'static, str> {
        match self {
            Self::Changed { .. } | Self::Sending { .. } | Self::Done(_) => "change".into(),
            Self::Ready { path, .. } => format!("ready {}", path.display()).into(),
            Self::Problem(_) => "problem".into(),
        }
    }

    /// How long it stays up; a message sent stays while it is held, and a problem and a file that is
    /// ready until closed.
    fn secs(&self) -> Option<f64> {
        match self {
            Self::Changed { .. } | Self::Done(_) => Some(CHANGE_SECS),
            Self::Sending { .. } | Self::Ready { .. } | Self::Problem(_) => None,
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
        for notice in told_together(std::mem::take(&mut self.said)) {
            let (key, secs) = (notice.kind().into_owned(), notice.secs());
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

/// What a notice counts: messages, or conversations while the list is by conversation, as Gmail
/// says "Archived 2 conversations".
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Counted {
    Messages(usize),
    Conversations(usize),
}

impl Counted {
    fn is_one(self) -> bool {
        matches!(self, Self::Messages(1) | Self::Conversations(1))
    }
}

impl std::fmt::Display for Counted {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match *self {
            Self::Messages(1) => write!(f, "1 message"),
            Self::Messages(n) => write!(f, "{n} messages"),
            Self::Conversations(1) => write!(f, "1 conversation"),
            Self::Conversations(n) => write!(f, "{n} conversations"),
        }
    }
}

/// What `action` did to the `counted` messages or conversations, as its notice says it:
/// "Archived", "Moved 3 messages to Trash", "Archived 2 conversations", "Snoozed until Mon 14 Dec,
/// 08:00", "Muted", "Moved to Promotions". `None` for what shows where it happened (read, flagged, labelled) and for what
/// can't be taken back.
pub(crate) fn what_changed(store: &MailStore, action: &Action, counted: Counted) -> Option<String> {
    let one = counted.is_one();
    let to = match action {
        Action::Archive if one => return Some("Archived".to_owned()),
        Action::Archive => return Some(format!("Archived {counted}")),
        Action::Snooze { until } => {
            let until = ore_ui::format::coming(*until, ore_ui::format::now());
            return Some(if one {
                format!("Snoozed until {until}")
            } else {
                format!("Snoozed {counted} until {until}")
            });
        }
        // A conversation is muted whole, however many of its messages there are.
        Action::Mute(true) => return Some("Muted".to_owned()),
        Action::Mute(false) => return Some("Unmuted".to_owned()),
        Action::Trash => "Trash",
        Action::MarkJunk => "Junk",
        Action::MoveToInbox => "Inbox",
        Action::Move { to, .. } => store.mailbox(*to)?.title(),
        // Into a tab of the Inbox, with all mail from the same senders.
        Action::Sort(category) => category.title(),
        Action::MarkRead(_)
        | Action::Flag(_)
        | Action::MarkImportant(_)
        | Action::Labels { .. }
        | Action::DeleteForever => return None,
    };
    Some(if one { format!("Moved to {to}") } else { format!("Moved {counted} to {to}") })
}

/// `said` with the problems in it as one notice: as each takes the place of the last, those that came
/// up together would leave the person the last alone.
fn told_together(said: Vec<Notice>) -> Vec<Notice> {
    let mut told: Vec<Notice> = Vec::with_capacity(said.len());
    for notice in said {
        let before = told.iter_mut().find_map(|told| match told {
            Notice::Problem(whys) => Some(whys),
            _ => None,
        });
        match (notice, before) {
            (Notice::Problem(why), Some(whys)) if whys.contains(&why) => {}
            (Notice::Problem(why), Some(whys)) => {
                whys.push(' ');
                whys.push_str(&why);
            }
            (notice, _) => told.push(notice),
        }
    }
    told
}

#[cfg(test)]
mod tests;
