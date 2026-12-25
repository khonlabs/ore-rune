//! What the person is told of each message they send, until it has gone. A notice follows it from the
//! moment it leaves their hands: that it is being sent, with the way to take it back while it is held;
//! that it went, with the way to its copy; or, the first time a try comes to nothing, why, and that Ore
//! keeps trying. One that can't go until the person does something, or hasn't gone for long
//! ([`OVERDUE`]), is told of in a notice that stays until it goes or is dealt with, all such messages in
//! one, and by the system where Ore is out of sight. A message that waits for its time, or waited as Ore
//! opened, goes without a word: only that it can't is told.

use std::collections::BTreeMap;

use jiff::SignedDuration;
use ore_core::{MailboxRole, MessageId, OutboxId, Phase, Queued, Timestamp, Went, display_subject};
use ore_ui::format;

use super::super::history::ChangeId;
use super::super::notices::Slot;
use crate::App;
use crate::app::Notice;

/// How long after a message was sent the person is told again that it hasn't gone, for good.
const OVERDUE: SignedDuration = SignedDuration::from_mins(15);

/// What the person was last told of a message in the outbox.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Told {
    /// That it is being sent.
    Sending,
    /// That it hasn't gone, as `said`.
    Failing { how: Failing, said: String },
}

/// How a message that hasn't gone fails, each worse than the one before.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Failing {
    /// A try came to nothing; Ore keeps trying.
    Late,
    /// The same, long after it was sent, or until the person signs in to its account again.
    Overdue,
    /// Ore tries no more until the person has it do so.
    Unsent,
}

/// What happens to a message, as far as the person is to know.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Event {
    /// They have it sent.
    Sent,
    /// A try came to nothing, which leaves it so.
    Failed { how: Failing, said: String },
    /// It went.
    Went,
}

/// What a step tells the person.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Tell {
    Nothing,
    Sending,
    /// It hasn't gone yet, as said.
    Late(String),
    /// It is among those that can't go, or haven't for long.
    Trouble,
    /// It went, as it was to.
    Sent,
    /// It went, after they were told that it hadn't.
    SentAtLast,
}

fn step(told: &mut Option<Told>, event: Event) -> Tell {
    let (next, tell) = match (told.take(), event) {
        (_, Event::Sent) => (Some(Told::Sending), Tell::Sending),
        // As they know, or not as bad.
        (Some(Told::Failing { how, said }), Event::Failed { how: now, .. }) if how >= now => {
            (Some(Told::Failing { how, said }), Tell::Nothing)
        }
        (_, Event::Failed { how, said }) => {
            let tell = if how == Failing::Late { Tell::Late(said.clone()) } else { Tell::Trouble };
            (Some(Told::Failing { how, said }), tell)
        }
        (None, Event::Went) => (None, Tell::Nothing),
        (Some(Told::Sending), Event::Went) => (None, Tell::Sent),
        (Some(Told::Failing { .. }), Event::Went) => (None, Tell::SentAtLast),
    };
    *told = next;
    tell
}

/// What the person was told of the messages in the outbox: nothing of one that isn't here.
#[derive(Debug, Default)]
pub(crate) struct Departures(BTreeMap<OutboxId, Told>);

impl Departures {
    fn step(&mut self, id: OutboxId, event: Event) -> Tell {
        let mut told = self.0.remove(&id);
        let tell = step(&mut told, event);
        self.0.extend(told.map(|told| (id, told)));
        tell
    }

    /// What says of the messages that can't go, or haven't for long, that they haven't.
    fn trouble(&self) -> Option<String> {
        let said: Vec<&String> = self
            .0
            .values()
            .filter_map(|told| match told {
                Told::Failing { how: Failing::Overdue | Failing::Unsent, said } => Some(said),
                Told::Sending | Told::Failing { how: Failing::Late, .. } => None,
            })
            .collect();
        match said[..] {
            [] => None,
            [said] => Some(said.clone()),
            _ => Some(format!("{} messages haven’t been sent.", said.len())),
        }
    }
}

/// How `queued`, a try of which came to nothing, stands at `now`, and what says so: none when it goes on
/// at once, or has yet to be tried.
fn failing(queued: &Queued, now: Timestamp) -> Option<(Failing, String)> {
    let subject = display_subject(&queued.draft.subject);
    let maybe_sent = queued.phase.maybe_sent();
    let (error, goes_on) = match &queued.phase {
        Phase::Held { .. } | Phase::Scheduled { .. } | Phase::Preparing { .. } | Phase::Sending { .. } => return None,
        Phase::Unsent { error, .. } if maybe_sent => {
            return Some((Failing::Unsent, format!("“{subject}” may not have been sent. {error}")));
        }
        Phase::Unsent { error, .. } => return Some((Failing::Unsent, format!("Couldn’t send “{subject}”. {error}"))),
        Phase::Settling { error, .. } => (error, "Ore finds out while it’s open."),
        Phase::Retrying { error, .. } => (error, "Ore keeps trying while it’s open."),
    };
    let hasnt = if maybe_sent { "may not have been sent" } else { "hasn’t been sent" };
    let is_overdue = now.duration_since(queued.stamp.date) >= OVERDUE;
    let how = if is_overdue { Failing::Overdue } else { Failing::Late };
    Some((how, format!("“{subject}” {hasnt} yet. {error} {goes_on}")))
}

impl App {
    /// Tells the person that message `id`, which they just had sent, is on its way: `undo` takes it
    /// back.
    pub(super) fn tell_sending(&mut self, id: OutboxId, undo: Option<ChangeId>) {
        self.tell_of(id, Event::Sent, undo);
    }

    /// Tells the person that a try of message `id` came to nothing, if they have yet to know, and what
    /// becomes of it.
    pub(super) fn tell_failed(&mut self, id: OutboxId) {
        let failing = self.store.queued(id).and_then(|queued| failing(queued, format::now()));
        let Some((how, said)) = failing else { return };
        // Quitting waited for it, and would go on as if it had gone: no one finds out while Ore is closed.
        let how = if self.quitting.is_waiting() { how.max(Failing::Overdue) } else { how };
        self.tell_of(id, Event::Failed { how, said }, None);
    }

    /// Tells the person that message `id` waits for them to sign in to its account again.
    pub(super) fn tell_barred(&mut self, id: OutboxId) {
        let Some(queued) = self.store.queued(id) else { return };
        let Phase::Retrying { error, .. } = &queued.phase else { return };
        let subject = display_subject(&queued.draft.subject);
        let said = format!("“{subject}” hasn’t been sent yet. {error} Reconnect its account in Settings, and it goes.");
        self.tell_of(id, Event::Failed { how: Failing::Overdue, said }, None);
    }

    /// The mail opened: tells the person of what went wrong as Ore closed, or before, and still waits
    /// for them.
    pub(crate) fn tell_left_unsent(&mut self) {
        self.departures = Departures::default();
        let unsent = self.store.outbox().filter(|queued| matches!(queued.phase, Phase::Unsent { .. }));
        for id in unsent.map(|queued| queued.id).collect::<Vec<_>>() {
            self.tell_failed(id);
        }
    }

    /// Tells the person of the messages that went since the last look, and no more of those that left the
    /// outbox otherwise.
    pub(crate) fn tell_departed(&mut self) {
        for went in self.store.take_went() {
            self.tell_went(&went);
        }
        let left: Vec<OutboxId> =
            self.departures.0.keys().copied().filter(|id| self.store.queued(*id).is_none()).collect();
        for id in left {
            self.tell_no_more(id);
        }
    }

    /// Tells the person that a message `went`, where they were told of it before.
    fn tell_went(&mut self, went: &Went) {
        let trouble = self.departures.trouble();
        let what = match self.departures.step(went.id, Event::Went) {
            Tell::Sent => "Message sent".to_owned(),
            Tell::SentAtLast => format!("“{}” was sent", display_subject(&went.subject)),
            _ => return,
        };
        let copy = self.copy_in_sent(went);
        self.notices.say(Notice::Sent { message: went.id, what, account: went.account, copy });
        self.follow_trouble(trouble);
    }

    /// The copy Sent has of the message that `went`: one sent to oneself is in the Inbox as well, under
    /// the same Message-ID.
    fn copy_in_sent(&self, went: &Went) -> Option<MessageId> {
        let sent = self.store.mailbox_with_role(went.account, MailboxRole::Sent)?.id;
        let mut copies = self.store.identified(went.account, &went.message_id);
        copies.find(|copy| copy.is_filed_in(sent)).map(|copy| copy.id)
    }

    /// The person has dealt with message `id`: what they were told of it closes.
    pub(super) fn tell_no_more(&mut self, id: OutboxId) {
        let trouble = self.departures.trouble();
        self.departures.0.remove(&id);
        self.notices.close(Slot::Message(id));
        self.follow_trouble(trouble);
    }

    /// Moves what the person was told of message `id` on by `event`, and tells them what that calls for.
    fn tell_of(&mut self, id: OutboxId, event: Event, undo: Option<ChangeId>) {
        let trouble = self.departures.trouble();
        match self.departures.step(id, event) {
            Tell::Nothing | Tell::Sent | Tell::SentAtLast => {}
            Tell::Sending => self.notices.say(Notice::Sending { message: id, undo }),
            Tell::Late(why) => self.notices.say(Notice::Late { message: id, why }),
            Tell::Trouble => {
                let said = self.departures.trouble().unwrap_or_default();
                self.notices.close(Slot::Message(id));
                self.notices.say(Notice::Unsent(said.clone()));
                if !self.focused {
                    self.notifications.tell_unsent(&said);
                }
                return self.told_while_quitting();
            }
        }
        self.follow_trouble(trouble);
    }

    /// Has what tells of the messages that can't go tell of those there are now, fewer than it said
    /// `before`: unless the person closed it.
    fn follow_trouble(&mut self, before: Option<String>) {
        match self.departures.trouble() {
            now if now == before => {}
            Some(said) => self.notices.revise(Notice::Unsent(said)),
            None => {
                self.notices.close(Slot::Unsent);
                self.notifications.unsent_gone();
            }
        }
    }
}

#[cfg(test)]
mod tests;
