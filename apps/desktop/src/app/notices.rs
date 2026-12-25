//! What Ore tells the person over the foot of the window: what a change did, with the way to
//! take it back, and what went wrong.
//!
//! A change's notice closes on its own once it has been up a while, though not while the pointer
//! rests on it or the window is hidden, and the next change's takes its place. A message sent has one
//! that follows it, from its being sent to its having gone ([`super::outbox::Departures`]); those that
//! can't go share one that stays. A problem stays until the person closes it, and those that come up
//! together are told of as one; a file that came late stays until they open it or close it. rune-kit's
//! [`ToastStack`] keeps the time. A notice is said, or changed, where that comes up, a clock at hand
//! or not, and shows so from the next poll, which runs before the frame that follows draws.

use std::path::PathBuf;

use ore_core::{AccountId, Action, MailStore, MessageId, OutboxId};
use ore_ui::format;
use rune_kit::{ToastEffect, ToastEvent, ToastPage, ToastStack};

use super::history::ChangeId;

/// Seconds a change's notice stays up: time to read it and reach for Undo.
pub(crate) const CHANGE_SECS: f64 = 8.0;

/// One thing to tell the person.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Notice {
    /// What a change of the person's did ("Archived"), and that change, to take back.
    Changed { what: String, change: ChangeId },
    /// The message the person sent is on its way, as `what` says: while it is held, `undo` takes it back.
    Sending { message: OutboxId, what: String, undo: Option<ChangeId> },
    /// The message went, as `what` says, from `account`: its `copy` in Sent opens from here.
    Sent { message: OutboxId, what: String, account: AccountId, copy: Option<MessageId> },
    /// The message hasn't gone yet, for the reason said, and Ore keeps trying.
    Late { message: OutboxId, why: String },
    /// What says of the messages that can't go, or haven't for long, that they haven't: once the person
    /// signs in again to the account it `reconnects`, they do.
    Unsent { said: String, reconnects: Option<AccountId> },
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
            Self::Changed { what, .. }
            | Self::Ready { what, .. }
            | Self::Sending { what, .. }
            | Self::Sent { what, .. } => what,
            Self::Problem(why) | Self::Done(why) | Self::Late { why, .. } | Self::Unsent { said: why, .. } => why,
        }
    }

    /// Whether it says its first words of a message, whose subject may be of any length, and is read by
    /// those.
    pub(crate) fn is_cut_short(&self) -> bool {
        matches!(self, Self::Sending { .. } | Self::Sent { .. })
    }

    /// The change it reports, for its Undo to take back.
    pub(crate) fn change(&self) -> Option<ChangeId> {
        match self {
            Self::Changed { change, .. } => Some(*change),
            Self::Sending { undo, .. } => *undo,
            Self::Sent { .. }
            | Self::Late { .. }
            | Self::Unsent { .. }
            | Self::Problem(_)
            | Self::Done(_)
            | Self::Ready { .. } => None,
        }
    }

    /// Whether it says something is wrong, to be told at once, over what a screen reader is saying.
    pub(crate) fn is_alert(&self) -> bool {
        matches!(self, Self::Problem(_) | Self::Unsent { .. })
    }

    fn slot(&self) -> Slot {
        match self {
            Self::Changed { .. } | Self::Done(_) => Slot::Change,
            Self::Sending { message, .. } | Self::Sent { message, .. } | Self::Late { message, .. } => {
                Slot::Message(*message)
            }
            Self::Unsent { .. } => Slot::Unsent,
            Self::Ready { path, .. } => Slot::File(path.clone()),
            Self::Problem(_) => Slot::Problem,
        }
    }

    /// How long it stays up; a message on its way, those that can't go, a problem and a file that is
    /// ready stay until that is over or the person closes them.
    fn secs(&self) -> Option<f64> {
        match self {
            Self::Changed { .. } | Self::Done(_) | Self::Sent { .. } | Self::Late { .. } => Some(CHANGE_SECS),
            Self::Sending { .. } | Self::Unsent { .. } | Self::Ready { .. } | Self::Problem(_) => None,
        }
    }

    fn reports(&self, change: ChangeId) -> bool {
        self.change() == Some(change)
    }
}

/// Where a notice shows: each takes the place of the one before it there. One change and one problem
/// show at most, one for each message sent and for each file that is ready, and one for all the
/// messages that can't go.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Slot {
    Change,
    Message(OutboxId),
    Unsent,
    File(PathBuf),
    Problem,
}

impl Slot {
    /// The key [`ToastStack`] knows it by.
    fn key(&self) -> String {
        format!("{self:?}")
    }
}

/// What the notices are to do from the next poll, by its clock.
#[derive(Debug)]
enum Word {
    Say(Notice),
    /// Say this where the notice in its place still shows: the person may have closed that.
    Revise(Notice),
    Close(Slot),
}

#[derive(Debug, Default)]
pub(crate) struct Notices {
    stack: ToastStack<Notice>,
    /// Since the last poll, in order.
    words: Vec<Word>,
}

impl Notices {
    pub(crate) fn say(&mut self, notice: Notice) {
        self.words.push(Word::Say(notice));
    }

    /// Has `notice` take the place of the one in its [`Slot`], unless the person closed that.
    pub(crate) fn revise(&mut self, notice: Notice) {
        self.words.push(Word::Revise(notice));
    }

    /// Closes the notice in `slot`, if one shows.
    pub(crate) fn close(&mut self, slot: Slot) {
        self.words.push(Word::Close(slot));
    }

    /// The notices showing, oldest first, each with its id.
    pub(crate) fn showing(&self) -> impl Iterator<Item = (u64, &Notice)> {
        self.stack.entries().iter().map(|entry| (entry.id, &entry.options))
    }

    /// Shows what was said since the last poll, closes what is over, and what is due at `now`. While the
    /// window isn't `visible`, no notice's time runs. True when what shows changed.
    pub(crate) fn poll(&mut self, now: f64, visible: bool) -> bool {
        let page = if visible { ToastPage::Shown } else { ToastPage::Hidden };
        if page != self.stack.page() {
            self.step(ToastEvent::Page { page, now });
        }
        let mut changed = false;
        for word in told_together(std::mem::take(&mut self.words)) {
            changed |= match word {
                Word::Say(notice) => self.show(notice, now),
                Word::Revise(notice) => self.revise_shown(notice),
                Word::Close(slot) => match self.shown_in(&slot) {
                    Some(id) => self.step(ToastEvent::Dismissed { id: Some(id), now }),
                    None => false,
                },
            };
        }
        self.step(ToastEvent::Tick { now }) || changed
    }

    fn show(&mut self, notice: Notice, now: f64) -> bool {
        let (key, secs) = (notice.slot().key(), notice.secs());
        self.step(ToastEvent::Shown { key, options: notice, secs, now });
        true
    }

    /// Has `notice` say what the one showing in its slot does, where it is and for as long. False when the
    /// person closed that.
    fn revise_shown(&mut self, notice: Notice) -> bool {
        let slot = notice.slot();
        let shown = self.stack.entries_mut().iter_mut().find(|entry| entry.options.slot() == slot);
        shown.map(|entry| entry.options = notice).is_some()
    }

    /// The notice showing in `slot`, by its id.
    fn shown_in(&self, slot: &Slot) -> Option<u64> {
        self.showing().find(|(_, notice)| notice.slot() == *slot).map(|(id, _)| id)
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
        self.words.retain(|word| !matches!(word, Word::Say(said) | Word::Revise(said) if said.reports(change)));
        let reporting: Vec<u64> =
            self.showing().filter(|(_, notice)| notice.reports(change)).map(|(id, _)| id).collect();
        for id in reporting {
            self.dismiss(id, now);
        }
    }

    /// `change` can't be taken back any more: the notice reporting it closes, or, of a message sent, goes on
    /// where it is without its Undo.
    pub(crate) fn past_undo(&mut self, change: ChangeId, now: f64) {
        let said = self.words.iter_mut().filter_map(|word| match word {
            Word::Say(notice) | Word::Revise(notice) => Some(notice),
            Word::Close(_) => None,
        });
        let showing = self.stack.entries_mut().iter_mut().map(|entry| &mut entry.options);
        for notice in said.chain(showing) {
            if let Notice::Sending { undo, .. } = notice {
                undo.take_if(|undo| *undo == change);
            }
        }
        self.withdraw(change, now);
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
        f.write_str(&match *self {
            Self::Messages(count) => format::counted(count, "message", "messages"),
            Self::Conversations(count) => format::counted(count, "conversation", "conversations"),
        })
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

/// `words` with the problems said in them as one notice: as each takes the place of the last, those that
/// came up together would leave the person the last alone.
fn told_together(words: Vec<Word>) -> Vec<Word> {
    let mut told: Vec<Word> = Vec::with_capacity(words.len());
    for word in words {
        let before = told.iter_mut().find_map(|told| match told {
            Word::Say(Notice::Problem(whys)) => Some(whys),
            _ => None,
        });
        match (word, before) {
            (Word::Say(Notice::Problem(why)), Some(whys)) if whys.contains(&why) => {}
            (Word::Say(Notice::Problem(why)), Some(whys)) => {
                whys.push(' ');
                whys.push_str(&why);
            }
            (word, _) => told.push(word),
        }
    }
    told
}

#[cfg(test)]
mod tests;
