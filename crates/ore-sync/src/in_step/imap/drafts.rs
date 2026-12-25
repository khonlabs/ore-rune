//! Drafts on an IMAP server, in orders drawn at random: the person writes, saves, stars, throws away,
//! discards and takes up drafts here while another device writes on them, deletes them and stars them
//! there, under the same weather as the rest of the account ([`Run`]). In the end each draft is there
//! once, as it was last written; none that was discarded is; and none written elsewhere is lost.
//!
//! A draft is told by its subject, which says how often it was written.

use std::panic::{self, AssertUnwindSafe};

use ore_core::{Action, Draft, DraftId, MailIntent, MailboxRole, MessageId, Prefill, Stamp};

use super::super::{ACCOUNT, Event, Held, Run, in_each_run};
use super::{BTreeSet, Elsewhere, ImapElsewhere, Store, TestServer, UidSet, in_memory};
use crate::dice::Dice;

/// What has to have come of a draft in the end.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Fate {
    /// On the server once, in the mailbox of this role.
    Kept(MailboxRole),
    /// Nowhere.
    Gone,
    /// Written here and touched elsewhere at once: whose word stands is no one's to say.
    Either,
}

/// A draft written here.
struct Written {
    draft: Draft,
    /// The message elsewhere it was taken up from.
    taken_from: Option<MessageId>,
    times: usize,
    fate: Fate,
}

struct Writing<'s> {
    run: Run<'s, ImapElsewhere<TestServer>>,
    here: Vec<Written>,
    /// Those last written elsewhere, by subject.
    there: Vec<(String, Fate)>,
    stamps: u128,
}

impl Writing<'_> {
    fn through(&mut self, dice: &mut Dice, steps: usize, breaks: bool, others: bool) {
        let is_closed = dice.below(4) == 0;
        self.run.settles(1);
        for _ in 0..steps {
            match dice.below(24) {
                0..=4 => self.writes(dice),
                5 => self.closes(dice),
                6 => self.discards(dice),
                7 => self.files(dice),
                8 if others => self.takes_up(dice),
                9 | 10 if others => self.other_does(dice),
                11..=14 => self.run.works(),
                15..=18 => self.run.answers(),
                19 if breaks => {
                    let words = (dice.below(3) > 0).then(|| dice.below(12));
                    self.run.logs(format!("the way breaks after {words:?}"));
                    self.run.server.fuse.set(words);
                }
                20 if breaks && dice.below(3) == 0 => self.run.loses_worker(),
                21 if is_closed => self.run.reopens(dice),
                _ => self.run.passes(*dice.one_of(&[1, 3, 6, 20, 60, 400])),
            }
        }
        self.run.server.fuse.set(None);
        self.run.logs("the weather clears".to_owned());
        self.run.hears(Event::Refresh);
        self.run.settles(14);
        self.ends_right(breaks);
    }

    /// The message shown here called `subject`.
    fn shown(&self, subject: &str) -> Option<MessageId> {
        self.run.shown().into_iter().find(|(shown, _)| shown == subject).map(|(_, id)| id)
    }

    /// The person writes on a draft whose composer is open, or a new one, and it is saved.
    fn writes(&mut self, dice: &mut Dice) {
        let open: Vec<usize> = (0..self.here.len()).filter(|&n| self.here[n].fate != Fate::Gone).collect();
        let n = if open.is_empty() || dice.below(3) == 0 {
            let id = DraftId::new(format!("draft-{}", self.here.len()));
            let account = self.run.store.account(ACCOUNT).unwrap();
            let draft = Draft { to: "ploy@example.com".into(), ..Draft::start(id, &Prefill::default(), account) };
            self.here.push(Written { draft, taken_from: None, times: 0, fate: Fate::Gone });
            self.here.len() - 1
        } else {
            *dice.one_of(&open)
        };
        self.saves(n);
    }

    fn saves(&mut self, n: usize) {
        self.stamps += 1000;
        let written = &mut self.here[n];
        written.times += 1;
        written.draft.subject = format!("Draft {n} written {} times", written.times);
        written.fate = Fate::Kept(MailboxRole::Drafts);
        let stamp = Stamp { date: self.run.now, unique: self.stamps };
        let filed = self.run.store.save_draft(written.draft.clone(), written.taken_from, stamp).unwrap();
        let subject = written.draft.subject.clone();
        self.run.logs(format!("the person: writes {subject:?}, filed as {filed:?}"));
    }

    fn closes(&mut self, dice: &mut Dice) {
        if self.here.is_empty() {
            return;
        }
        let draft = &self.here[dice.below(self.here.len())].draft;
        self.run.store.finish_draft(&draft.id, self.run.now);
        let subject = draft.subject.clone();
        self.run.logs(format!("the person: closes {subject:?}"));
    }

    /// Discarded, or sent: either way it is a draft no more.
    fn discards(&mut self, dice: &mut Dice) {
        if self.here.is_empty() {
            return;
        }
        let n = dice.below(self.here.len());
        let written = &mut self.here[n];
        if written.fate == Fate::Gone {
            return;
        }
        self.run.store.discard_draft(&written.draft.id, written.taken_from, self.run.now);
        if written.fate != Fate::Either {
            written.fate = Fate::Gone;
        }
        let subject = written.draft.subject.clone();
        self.run.logs(format!("the person: discards {subject:?}"));
    }

    /// The person stars a draft in the list, or throws it in Trash.
    fn files(&mut self, dice: &mut Dice) {
        if self.here.is_empty() {
            return;
        }
        let n = dice.below(self.here.len());
        let subject = self.here[n].draft.subject.clone();
        let Some(id) = self.shown(&subject) else { return };
        let action = if dice.below(3) == 0 { Action::Trash } else { Action::Flag(dice.below(3) > 0) };
        self.run.logs(format!("the person: {action:?} of {subject:?}"));
        if action == Action::Trash && self.here[n].fate != Fate::Either {
            self.here[n].fate = Fate::Kept(MailboxRole::Trash);
        }
        self.run.store.apply(&MailIntent::one(action, id), self.run.now).unwrap();
    }

    /// The person goes on here with a draft written elsewhere.
    fn takes_up(&mut self, dice: &mut Dice) {
        if self.there.is_empty() {
            return;
        }
        let from = dice.below(self.there.len());
        let subject = self.there[from].0.clone();
        let Some(id) = self.shown(&subject).filter(|&id| self.run.store.is_draft(id)) else { return };
        self.run.logs(format!("the person: takes up {subject:?}"));
        if self.there[from].1 != Fate::Either {
            self.there[from].1 = Fate::Gone;
        }
        let draft = DraftId::new(format!("draft-{}", self.here.len()));
        let account = self.run.store.account(ACCOUNT).unwrap();
        let draft = Draft { to: "ploy@example.com".into(), ..Draft::start(draft, &Prefill::default(), account) };
        self.here.push(Written { draft, taken_from: Some(id), times: 0, fate: Fate::Gone });
        self.saves(self.here.len() - 1);
    }

    /// Another device deletes a draft, stars it, or writes on it: which on IMAP is another message in
    /// its place.
    fn other_does(&mut self, dice: &mut Dice) {
        let drafts = self.run.server.names.iter().find(|(role, _)| *role == MailboxRole::Drafts).unwrap().1.clone();
        self.run.server.device.select(drafts.as_bytes()).unwrap();
        let held = self.run.server.read();
        let deed = dice.below(5);
        if held.is_empty() || deed == 0 {
            self.other_writes(&drafts, None);
            return;
        }
        let (uid, subject, ..) = dice.one_of(&held).clone();
        let one = UidSet::of([uid]);
        if deed == 1 {
            self.run.logs(format!("elsewhere: stars {subject:?}"));
            self.run.server.device.uid_store(&one, Store::Add, &["\\Flagged"]).unwrap();
            return;
        }
        // Theirs alone, unless what was done to it here is still on its way.
        for (_, fate) in self.there.iter_mut().filter(|(theirs, _)| *theirs == subject) {
            *fate = if *fate == Fate::Gone { Fate::Either } else { Fate::Gone };
        }
        let mine = subject.strip_prefix("Draft ").and_then(|rest| rest.split(' ').next()?.parse::<usize>().ok());
        if let Some(written) = mine.map(|n| &mut self.here[n]).filter(|written| written.fate != Fate::Gone) {
            written.fate = Fate::Either;
        }
        if deed == 2 {
            self.run.logs(format!("elsewhere: deletes {subject:?}"));
        } else {
            self.other_writes(&drafts, Some(&subject));
        }
        self.run.server.device.uid_expunge(&one).unwrap();
    }

    fn other_writes(&mut self, drafts: &str, on: Option<&str>) {
        let n = self.there.len();
        let subject = format!("Theirs {n}");
        self.run.logs(format!("elsewhere: writes {subject:?}, on {on:?}"));
        let source = format!(
            "From: Me <me@example.com>\r\nTo: Ploy <ploy@example.com>\r\nSubject: {subject}\r\n\
             Message-ID: <theirs-{n}@example.com>\r\n\r\nWhat it says.\r\n"
        );
        let flags = ["\\Draft", "\\Seen"];
        self.run.server.device.append(drafts.as_bytes(), &flags, Some(self.run.now), source.as_bytes()).unwrap();
        self.there.push((subject, Fate::Kept(MailboxRole::Drafts)));
    }

    /// Where the way `broke`, what was thrown in Trash may stay there though the draft was taken out again
    /// or discarded: where the answer to the move is lost, so is the copy's name there.
    fn ends_right(&mut self, broke: bool) {
        self.run.is_in_step();
        let held = self.run.server.held();
        let names = self.run.server.names.clone();
        let trash = names.iter().find(|(role, _)| *role == MailboxRole::Trash).unwrap().1.clone();
        let is_right = |subject: &str, is_of_it: &dyn Fn(&str) -> bool, fate: Fate| {
            let is_left = |held: &Held| {
                (held.subject != subject || fate == Fate::Gone) && held.standing.mailboxes.contains(&trash)
            };
            let of_it = held.iter().filter(|held| is_of_it(&held.subject));
            let copies: Vec<_> = of_it.filter(|held| !(broke && is_left(held))).collect();
            match fate {
                Fate::Kept(role) => {
                    let mailbox = &names.iter().find(|(named, _)| *named == role).unwrap().1;
                    let there = BTreeSet::from([mailbox.clone()]);
                    let [copy] = copies[..] else { panic!("{subject:?} is there {} times: {copies:?}", copies.len()) };
                    assert!(copy.subject == subject && copy.standing.mailboxes == there, "{subject:?} is {copy:?}");
                }
                Fate::Gone => assert!(copies.is_empty(), "{subject:?} is gone, and there: {copies:?}"),
                Fate::Either => assert!(copies.len() < 2, "{subject:?} is there twice: {copies:?}"),
            }
        };
        for (n, written) in self.here.iter().enumerate() {
            is_right(&written.draft.subject, &|held| held.starts_with(&format!("Draft {n} ")), written.fate);
        }
        for (subject, fate) in &self.there {
            is_right(subject, &|held| held == subject, *fate);
        }
    }
}

fn end_right(runs: u64, breaks: bool, others: bool, without: &[&str]) {
    in_each_run(runs, |dice, log| {
        let mut server = in_memory(without);
        let mut writing = Writing { run: Run::new(&mut server), here: Vec::new(), there: Vec::new(), stamps: 0 };
        let ended = panic::catch_unwind(AssertUnwindSafe(|| writing.through(dice, 60, breaks, others)));
        *log = std::mem::take(&mut writing.run.log);
        ended
    });
}

#[test]
fn drafts_only_the_person_writes_end_right() {
    end_right(150, false, false, &[]);
}

#[test]
fn drafts_written_on_elsewhere_too_end_right() {
    end_right(150, false, true, &[]);
}

#[test]
fn drafts_end_right_though_connections_break() {
    end_right(150, true, false, &[]);
    end_right(150, true, true, &[]);
}

#[test]
fn drafts_on_a_server_that_offers_little_end_right() {
    for without in [&["UIDPLUS"][..], &["MOVE", "UIDPLUS", "CONDSTORE", "LITERAL+"]] {
        end_right(100, true, true, without);
    }
}
