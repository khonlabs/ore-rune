//! What the person does to their mail in a run, and what Ore does for them as they once told it to: each
//! is their last word on the message, which its server is to have in the end, unless something done
//! elsewhere had a hand in it since.

use std::collections::{BTreeMap, BTreeSet};

use jiff::SignedDuration;
use ore_core::{Action, MailIntent, MailboxRole, MessageId, Timestamp};

use super::{ACCOUNT, Elsewhere, Run, Standing, brief};
use crate::dice::Dice;

/// What the person last did of a message that nothing done elsewhere has touched since, as it then
/// showed: none of what they left as it was, or that someone else had a hand in.
#[derive(Clone, Debug, Default)]
pub(super) struct LastWord {
    pub mailboxes: Option<BTreeSet<String>>,
    pub seen: Option<bool>,
    pub flagged: Option<bool>,
    pub deleted: bool,
}

impl LastWord {
    /// Whether a message that stands so on its server is as this says.
    pub fn holds_of(&self, standing: &Standing) -> bool {
        self.mailboxes.as_ref().is_none_or(|mailboxes| *mailboxes == standing.mailboxes)
            && self.seen.is_none_or(|seen| seen == standing.seen)
            && self.flagged.is_none_or(|flagged| flagged == standing.flagged)
    }
}

/// How a message shows here, but in the mailboxes it is to be in: the Inbox, once its snooze is over. And
/// since when it waits for its server to be asked.
struct Shown {
    subject: String,
    standing: Standing,
    waiting: Option<Timestamp>,
}

impl<S: Elsewhere> Run<'_, S> {
    pub(super) fn person_does(&mut self, dice: &mut Dice) {
        let shown = self.shown();
        if shown.is_empty() {
            return;
        }
        let (subject, id) = dice.one_of(&shown).clone();
        let custom = self.store.mailbox_with_role(ACCOUNT, MailboxRole::Custom).map(|mailbox| mailbox.id);
        let action = match dice.below(16) {
            0 | 1 => Action::MarkRead(dice.below(3) > 0),
            2 | 3 => Action::Flag(dice.below(2) == 0),
            4 | 5 => Action::Archive,
            6 => Action::Trash,
            7 => Action::MarkJunk,
            8 | 9 => Action::MoveToInbox,
            10 => match custom {
                Some(to) => Action::Move { to, from: None },
                None => return,
            },
            11 | 12 => {
                Action::Snooze { until: self.now + SignedDuration::from_secs(*dice.one_of(&[2, 30, 300, 2_000])) }
            }
            13 => Action::Mute(true),
            14 => Action::Mute(false),
            _ => return self.person_deletes(subject, id),
        };
        self.logs(format!("the person: {action:?} of {subject}, in {}", brief(&self.standing(id))));
        let undo = self.person_has(|run| run.store.apply(&MailIntent::one(action, id), run.now)).unwrap();
        self.undo = Some((undo, subject));
    }

    /// The person deletes the message `id`, called `subject`, for good, if it was thrown away.
    fn person_deletes(&mut self, subject: String, id: MessageId) {
        if !self.store.is_discarded(self.store.message(id).unwrap()) {
            return;
        }
        self.logs(format!("the person: deletes {subject} for good, in {}", brief(&self.standing(id))));
        self.settles_contest(&subject, id);
        let name = self.store.server_copy(id).and_then(|copy| copy.reference.as_ref()).map(ToString::to_string);
        let is_no_name = |name: &String| self.server.held().iter().all(|held| held.name != *name);
        let is_misnamed = self.renumbered.contains(&subject) && name.as_ref().is_some_and(is_no_name);
        self.store.apply(&MailIntent::one(Action::DeleteForever, id), self.now).unwrap();
        if self.contested.contains(&subject) || is_misnamed {
            self.said.remove(&subject);
            self.unsure.insert(subject);
        } else {
            self.said.insert(subject.clone(), LastWord { deleted: true, ..LastWord::default() });
            self.deleted.insert(subject);
        }
    }

    pub(super) fn person_takes_back(&mut self) {
        let Some((undo, subject)) = self.undo.take() else { return };
        self.logs(format!("the person takes back the last, of {subject}"));
        self.person_has(|run| run.store.undo(&undo, run.now));
    }

    /// The person does `deed`: what it leaves otherwise than it was is as they want it.
    pub(super) fn person_has<T>(&mut self, deed: impl FnOnce(&mut Self) -> T) -> T {
        self.has_the_last_word(deed, |_, _| true)
    }

    /// Does `work`, in which Ore may do of itself what the person once told it to: file what a filter
    /// finds, keep a muted conversation out of the Inbox, bring a snoozed one back as it is answered. That
    /// is told from what the server said by its waiting from now on for the server to be asked, or no more:
    /// now is another moment than any the person did something at.
    pub(super) fn ore_does<T>(&mut self, work: impl FnOnce(&mut Self) -> T) -> T {
        self.now += SignedDuration::from_millis(1);
        self.has_the_last_word(work, |before, after| before.waiting != after.waiting)
    }

    /// Does `deed`, after which the person has the last word on what of each message it changed, where that
    /// `is_theirs`. A message new here is held against what its server says of it.
    fn has_the_last_word<T>(
        &mut self,
        deed: impl FnOnce(&mut Self) -> T,
        is_theirs: impl Fn(&Shown, &Shown) -> bool,
    ) -> T {
        let (revision, mut before) = (self.store.revision(), self.all_shown());
        let done = deed(self);
        if self.store.revision() == revision {
            return done;
        }
        for (id, after) in self.all_shown() {
            let before = before.remove(&id).or_else(|| {
                let standing = self.placed(&self.store.server_copy(id)?.placement());
                Some(Shown { subject: after.subject.clone(), standing, waiting: None })
            });
            let Some(before) = before.filter(|before| is_theirs(before, &after)) else { continue };
            let (was, is) = (before.standing, after.standing);
            if was == is {
                continue;
            }
            self.settles_contest(&after.subject, id);
            if self.contested.contains(&after.subject) {
                continue;
            }
            // What is filed where the server has no such mailbox any more stays where it was in the end.
            let is_there = is.mailboxes.iter().all(|mailbox| self.is_mailbox(mailbox));
            let word = self.said.entry(after.subject).or_default();
            if is.mailboxes != was.mailboxes {
                word.mailboxes = is_there.then_some(is.mailboxes);
            }
            if is.seen != was.seen {
                word.seen = Some(is.seen);
            }
            if is.flagged != was.flagged {
                word.flagged = Some(is.flagged);
            }
        }
        done
    }

    fn all_shown(&self) -> BTreeMap<MessageId, Shown> {
        let shown = self.shown().into_iter().map(|(subject, id)| {
            let mut standing = self.standing(id);
            if self.store.snoozed_until(id).is_some() {
                standing.mailboxes = BTreeSet::from([self.called(MailboxRole::Inbox)]);
            }
            (id, Shown { subject, standing, waiting: self.store.waiting_since(id) })
        });
        shown.collect()
    }

    /// The person changes the message `id`, called `subject`: once Ore knows how the server has it, what
    /// was done to it elsewhere was heard of, and the person has the last word again.
    fn settles_contest(&mut self, subject: &str, id: MessageId) {
        // Seen where it went and not yet gone from where it was, it shows as two: one is no more, and what
        // was done to that one may have been for nothing.
        if self.shown().iter().filter(|(shown, _)| shown == subject).count() > 1 {
            self.said.remove(subject);
            self.contested.insert(subject.to_owned());
            return;
        }
        if self.contested.contains(subject)
            && let Some(copy) = self.store.server_copy(id)
            && let Some(name) = &copy.reference
        {
            let known = (name.to_string(), self.placed(&copy.placement()));
            if self.server.held().into_iter().any(|held| (held.name, held.standing) == known) {
                self.contested.remove(subject);
            }
        }
    }
}
