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
    /// That it hasn't gone, or may not have.
    Failing(Stands),
}

/// How a message stands that isn't known to have gone.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Stands {
    how: Failing,
    /// Whether it may have gone all the same, which no one can say.
    maybe_sent: bool,
    /// What tells the person so.
    said: String,
}

/// How a message that isn't known to have gone fails, each worse than the one before.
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
    Failed(Stands),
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
        (Some(Told::Failing(before)), Event::Failed(now)) if before.how > now.how => {
            (Some(Told::Failing(before)), Tell::Nothing)
        }
        (Some(Told::Failing(before)), Event::Failed(now)) if before.how == now.how => {
            let tell = if now.how == Failing::Late { Tell::LateStill(now.said.clone()) } else { Tell::Nothing };
            (Some(Told::Failing(now)), tell)
        }
        (_, Event::Failed(now)) => {
            let tell = if now.how == Failing::Late { Tell::Late(now.said.clone()) } else { Tell::Trouble };
            (Some(Told::Failing(now)), tell)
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

    /// What says of the messages that can't go, or haven't for long, that they haven't, or may not have.
    fn trouble(&self) -> Option<Trouble> {
        let troubled = self.0.values().filter_map(|told| match told {
            Told::Failing(stands) if stands.how > Failing::Late => Some(stands),
            Told::Sending | Told::Failing(_) => None,
        });
        let troubled: Vec<&Stands> = troubled.collect();
        let first = *troubled.first()?;
        let barred = if let Failing::Barred(account) = first.how { Some(account) } else { None };
        let barred = barred.filter(|account| troubled.iter().all(|stands| stands.how == Failing::Barred(*account)));
        let maybe_sent = troubled.iter().filter(|stands| stands.maybe_sent).count();
        let said = match (troubled.len(), barred) {
            (1, _) => first.said.clone(),
            (count, None) => unsent(count - maybe_sent, maybe_sent),
            (count, Some(_)) => {
                let goes = if maybe_sent == 0 { "they go" } else { "Ore goes on with them" };
                format!("{} Reconnect their account, and {goes}.", unsent(count - maybe_sent, maybe_sent))
            }
        };
        Some(Trouble { said, barred })
    }

    /// Whether the person was told that message `id` waits for them to sign in to its account again.
    pub(crate) fn is_barred(&self, id: OutboxId) -> bool {
        matches!(self.0.get(&id), Some(Told::Failing(Stands { how: Failing::Barred(_), .. })))
    }

    /// The messages the person was told wait for them to sign in to `account` again.
    fn barred_from(&self, account: AccountId) -> Vec<OutboxId> {
        let is_barred =
            |told: &Told| matches!(told, Told::Failing(Stands { how: Failing::Barred(from), .. }) if *from == account);
        self.0.iter().filter(|(_, told)| is_barred(told)).map(|(id, _)| *id).collect()
    }
}

/// "2 messages haven’t been sent, and 1 may not have been.": how many didn't go, and how many no one can say
/// went.
fn unsent(not_sent: usize, maybe_sent: usize) -> String {
    let messages = |count: usize| format::counted(count, "message", "messages");
    let havent = if not_sent == 1 { "hasn’t" } else { "haven’t" };
    match (not_sent, maybe_sent) {
        (_, 0) => format!("{} {havent} been sent.", messages(not_sent)),
        (0, _) => format!("{} may not have been sent.", messages(maybe_sent)),
        _ => format!("{} {havent} been sent, and {maybe_sent} may not have been.", messages(not_sent)),
    }
}

/// How `queued`, a try of which came to nothing, stands at `now`, and what says so: none when it goes on
/// at once, or has yet to be tried.
fn failing(queued: &Queued, now: Timestamp) -> Option<Stands> {
    let subject = display_subject(&queued.draft.subject);
    let maybe_sent = queued.phase.maybe_sent();
    let (error, goes_on) = match &queued.phase {
        Phase::Held { .. } | Phase::Scheduled { .. } | Phase::Preparing { .. } | Phase::Sending { .. } => return None,
        Phase::Unsent { error, .. } => {
            let said = match maybe_sent {
                true => format!("“{subject}” may not have been sent. {error}"),
                false => format!("Couldn’t send “{subject}”. {error}"),
            };
            return Some(Stands { how: Failing::Unsent, maybe_sent, said });
        }
        phase @ (Phase::Settling { error, .. } | Phase::Retrying { error, .. }) => {
            let finds_out = phase.is_unsettled();
            (error, if finds_out { "Ore finds out while it’s open." } else { "Ore keeps trying while it’s open." })
        }
    };
    let is_overdue = now.duration_since(queued.stamp.date) >= OVERDUE;
    let how = if is_overdue { Failing::Overdue } else { Failing::Late };
    let said = format!("“{subject}” {} yet. {error} {goes_on}", hasnt_been_sent(maybe_sent));
    Some(Stands { how, maybe_sent, said })
}

fn hasnt_been_sent(maybe_sent: bool) -> &'static str {
    if maybe_sent { "may not have been sent" } else { "hasn’t been sent" }
}

/// How `queued` stands, whose account's server doesn't let Ore in, and what says so: none when it doesn't
/// wait for that.
fn barred(queued: &Queued) -> Option<Stands> {
    let (error, goes_on) = match &queued.phase {
        phase @ (Phase::Settling { error, .. } | Phase::Retrying { error, .. }) => {
            (error, if phase.is_unsettled() { "Ore finds out" } else { "it goes" })
        }
        Phase::Held { .. }
        | Phase::Scheduled { .. }
        | Phase::Preparing { .. }
        | Phase::Sending { .. }
        | Phase::Unsent { .. } => return None,
    };
    let (subject, maybe_sent) = (display_subject(&queued.draft.subject), queued.phase.maybe_sent());
    let hasnt = hasnt_been_sent(maybe_sent);
    let said = format!("“{subject}” {hasnt} yet. {error} Reconnect its account, and {goes_on}.");
    Some(Stands { how: Failing::Barred(queued.account()), maybe_sent, said })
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
        self.tell_failing(failing.into_iter().map(|stands| (id, stands)).collect());
    }

    /// Tells the person that all that waits to go from `account` waits for them to sign in to it again.
    pub(super) fn tell_barred(&mut self, account: AccountId) {
        let waiting = self.store.outbox().filter(|queued| queued.account() == account);
        let barred = waiting.filter_map(|queued| barred(queued).map(|stands| (queued.id, stands)));
        self.tell_failing(barred.collect());
    }

    /// The person signed in to `account` again: what waited for that goes now.
    pub(crate) fn tell_let_in(&mut self, account: AccountId) {
        for id in self.departures.barred_from(account) {
            self.tell_sending(id, None);
        }
    }

    /// The mail opened: what waited for another try has one now, as nothing it failed for need still be so,
    /// and the person is told of what goes, now or as soon as it is no longer held, of what Ore finds out
    /// about, and of what can't go until they deal with it. What they took for sent yesterday isn't to go today
    /// without a word.
    pub(crate) fn tell_left_unsent(&mut self) {
        self.departures = Departures::default();
        self.try_all_again();
        let now = format::now();
        let goes = |queued: &Queued| matches!(queued.phase, Phase::Held { .. }) || self.store.is_going(queued.id, now);
        let left: Vec<(OutboxId, bool)> = self.store.outbox().map(|queued| (queued.id, goes(queued))).collect();
        for (id, goes) in left {
            if goes { self.tell_sending(id, None) } else { self.tell_failed(id) }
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
    fn tell_failing(&mut self, failed: Vec<(OutboxId, Stands)>) {
        let before = self.departures.trouble();
        let mut worst = None;
        for (id, stands) in failed {
            let how = stands.how;
            match self.departures.step(id, Event::Failed(stands)) {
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
