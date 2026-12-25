//! What the person is told of each message they send, until it has gone. A notice follows it from the
//! moment it leaves their hands: that it is being sent, with the way to take it back while it is held;
//! that it went, with the way to its copy; or, the first time a try comes to nothing, why, and that Ore
//! keeps trying. One that can't go until the person does something, or hasn't gone for long
//! ([`OVERDUE`]), is told of in a notice that stays until it goes or is dealt with, all such messages in
//! one, and by the system where Ore is out of sight. A message that goes at the time the person chose for
//! it goes without a word, while Ore is open: only that it can't is told.

use std::collections::BTreeMap;

use jiff::SignedDuration;
use ore_core::adding::Reconnection;
use ore_core::{AccountId, MailboxRole, MessageId, OutboxId, Phase, Queued, Timestamp, Went, display_subject};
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
    /// The same, long after it was sent.
    Overdue,
    /// Its server doesn't let Ore in: it waits for the person to sign in to this account again.
    Barred(AccountId),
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
    /// What they were told of its being late, as it now is.
    LateStill(String),
    /// It is among those that can't go, or haven't for long.
    Trouble,
    Sent,
}

fn step(told: &mut Option<Told>, event: Event) -> Tell {
    let (next, tell) = match (told.take(), event) {
        (_, Event::Sent) => (Some(Told::Sending), Tell::Sending),
        // They know of worse, which only their dealing with it, or its going, ends.
        (Some(Told::Failing { how, said }), Event::Failed { how: now, .. }) if how > now => {
            (Some(Told::Failing { how, said }), Tell::Nothing)
        }
        (Some(Told::Failing { how, .. }), Event::Failed { how: now, said }) if how == now => {
            let tell = if how == Failing::Late { Tell::LateStill(said.clone()) } else { Tell::Nothing };
            (Some(Told::Failing { how, said }), tell)
        }
        (_, Event::Failed { how, said }) => {
            let tell = if how == Failing::Late { Tell::Late(said.clone()) } else { Tell::Trouble };
            (Some(Told::Failing { how, said }), tell)
        }
        (None, Event::Went) => (None, Tell::Nothing),
        (Some(_), Event::Went) => (None, Tell::Sent),
    };
    *told = next;
    tell
}

/// What is said of the messages that can't go, or haven't for long.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Trouble {
    said: String,
    /// The account they all wait for the person to sign in to again.
    barred: Option<AccountId>,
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
    fn trouble(&self) -> Option<Trouble> {
        let mut troubled = self.0.values().filter_map(|told| match told {
            Told::Failing { how: how @ (Failing::Overdue | Failing::Barred(_) | Failing::Unsent), said } => {
                Some((*how, said))
            }
            Told::Sending | Told::Failing { how: Failing::Late, .. } => None,
        });
        let (how, said) = troubled.next()?;
        let barred = |how| if let Failing::Barred(account) = how { Some(account) } else { None };
        let others: Vec<Failing> = troubled.map(|(how, _)| how).collect();
        let barred = barred(how).filter(|account| others.iter().all(|how| *how == Failing::Barred(*account)));
        let said = match (others.len() + 1, barred) {
            (1, _) => said.clone(),
            (count, None) => format!("{count} messages haven’t been sent."),
            (count, Some(_)) => format!("{count} messages haven’t been sent. Reconnect their account, and they go."),
        };
        Some(Trouble { said, barred })
    }

    /// The messages the person was told wait for them to sign in to `account` again.
    fn barred_from(&self, account: AccountId) -> Vec<OutboxId> {
        let is_barred =
            |told: &Told| matches!(told, Told::Failing { how: Failing::Barred(from), .. } if *from == account);
        self.0.iter().filter(|(_, told)| is_barred(told)).map(|(id, _)| *id).collect()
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

/// How `queued` stands, whose account's server doesn't let Ore in, and what says so: none when it doesn't
/// wait for that.
fn barred(queued: &Queued) -> Option<(Failing, String)> {
    let subject = display_subject(&queued.draft.subject);
    let said = match &queued.phase {
        Phase::Retrying { error, .. } => {
            format!("“{subject}” hasn’t been sent yet. {error} Reconnect its account, and it goes.")
        }
        Phase::Settling { error, .. } => {
            format!("“{subject}” may not have been sent yet. {error} Reconnect its account, and Ore finds out.")
        }
        Phase::Held { .. }
        | Phase::Scheduled { .. }
        | Phase::Preparing { .. }
        | Phase::Sending { .. }
        | Phase::Unsent { .. } => return None,
    };
    Some((Failing::Barred(queued.account()), said))
}

impl App {
    /// Tells the person that message `id`, which they had sent, is on its way: `undo` takes it back.
    pub(super) fn tell_sending(&mut self, id: OutboxId, undo: Option<ChangeId>) {
        let Some(queued) = self.store.queued(id) else { return };
        let what = format!("Sending “{}”…", display_subject(&queued.draft.subject));
        let trouble = self.departures.trouble();
        self.departures.step(id, Event::Sent);
        self.notices.say(Notice::Sending { message: id, what, undo });
        self.follow_trouble(trouble);
    }

    /// Tells the person that a try of message `id` came to nothing, if they have yet to know, and what
    /// becomes of it.
    pub(super) fn tell_failed(&mut self, id: OutboxId) {
        let failing = self.store.queued(id).and_then(|queued| failing(queued, format::now()));
        self.tell_failing(failing.into_iter().map(|(how, said)| (id, how, said)).collect());
    }

    /// Tells the person that all that waits to go from `account` waits for them to sign in to it again.
    pub(super) fn tell_barred(&mut self, account: AccountId) {
        let waiting = self.store.outbox().filter(|queued| queued.account() == account);
        let barred = waiting.filter_map(|queued| barred(queued).map(|(how, said)| (queued.id, how, said)));
        self.tell_failing(barred.collect());
    }

    /// The person signed in to `account` again: what waited for that goes now.
    pub(crate) fn tell_let_in(&mut self, account: AccountId) {
        for id in self.departures.barred_from(account) {
            self.tell_sending(id, None);
        }
    }

    /// The mail opened: tells the person of what goes now, having waited for Ore to open, and of what
    /// can't go until they deal with it.
    pub(crate) fn tell_left_unsent(&mut self) {
        self.departures = Departures::default();
        let now = format::now();
        let going = self.store.outbox().filter(|queued| self.store.is_going(queued.id, now));
        for id in going.map(|queued| queued.id).collect::<Vec<_>>() {
            self.tell_sending(id, None);
        }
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
        if self.departures.step(went.id, Event::Went) != Tell::Sent {
            return;
        }
        let what = format!("Sent “{}”", display_subject(&went.subject));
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

    /// Tells the person of messages that fail so, as they are said to: in one word of those that can't go,
    /// or haven't for long.
    fn tell_failing(&mut self, failed: Vec<(OutboxId, Failing, String)>) {
        let before = self.departures.trouble();
        let mut worst = None;
        for (id, how, said) in failed {
            match self.departures.step(id, Event::Failed { how, said }) {
                Tell::Late(why) => self.notices.say(Notice::Late { message: id, why }),
                Tell::LateStill(why) => self.notices.revise(Notice::Late { message: id, why }),
                Tell::Trouble => {
                    self.notices.close(Slot::Message(id));
                    worst = worst.max(Some(how));
                }
                Tell::Nothing | Tell::Sending | Tell::Sent => {}
            }
        }
        let Some(worst) = worst else { return self.follow_trouble(before) };
        self.tell_trouble_elsewhere();
        if let Some(trouble) = self.departures.trouble() {
            let notice = self.trouble_notice(trouble);
            self.notices.say(notice);
        }
        // Quitting asks about one that only waits for its next try; this waits for the person.
        if worst > Failing::Overdue {
            self.told_while_quitting();
        }
    }

    /// Has the system tell of the messages that can't go, or haven't for long, while Ore is out of sight.
    pub(crate) fn tell_trouble_elsewhere(&mut self) {
        if let Some(trouble) = self.departures.trouble().filter(|_| !self.focused) {
            self.notifications.tell_unsent(&trouble.said);
        }
    }

    /// Has what tells of the messages that can't go tell of those there are now, as they now stand, where
    /// that isn't as it was `before`: unless the person closed it.
    fn follow_trouble(&mut self, before: Option<Trouble>) {
        match self.departures.trouble() {
            now if now == before => {}
            Some(trouble) => {
                let notice = self.trouble_notice(trouble);
                self.notices.revise(notice);
            }
            None => {
                self.notices.close(Slot::Unsent);
                self.notifications.unsent_gone();
            }
        }
    }

    /// The notice of `trouble`, which offers to sign in again where that is all it takes, and Ore can.
    fn trouble_notice(&self, Trouble { said, barred }: Trouble) -> Notice {
        let account = barred.and_then(|account| self.store.account(account));
        let reconnects = account.filter(|account| Reconnection::of(account).is_some()).map(|account| account.id);
        Notice::Unsent { said, reconnects }
    }
}

#[cfg(test)]
mod tests;
