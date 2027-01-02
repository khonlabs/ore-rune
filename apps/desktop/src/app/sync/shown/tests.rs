//! Which of what servers answer the window is drawn again for: an account kept up to date with no
//! window, a poll at a time.

use std::time::Duration;

use jiff::SignedDuration;
use ore_calendar::CalendarStore;
use ore_core::sync::mail::{Ask, Event};
use ore_core::sync::{FULL_PASS_EVERY, Status};
use ore_core::{
    Account, Call, ChangeSet, DraftSave, MailStore, MailboxRole, RemoteMailbox, RemoteRef, SavedCopy, Scope,
    SearchHits, SearchPage, ServerError, ServerSearch, SyncCursor, SyncScope, SyncState, ThreadSearch, Timestamp,
};
use ore_feature_message_list::OlderMail;
use ore_mime::builder::Built;
use ore_sync::demo::DemoServer;
use ore_sync::{Answered, CalendarSession, Session, Transport, Watch};

use super::super::tests::{Broken, SYNCED, account, header, name, offline, server};
use super::super::{Providers, Revoker, Servers, Syncs};
use crate::app::wake::Wake;

/// The synced account alone, its server told of by no watch.
struct Mail {
    store: MailStore,
    syncs: Syncs,
    wake: Wake,
    now: Timestamp,
}

/// Of the polls that took an account to where nothing is under way, how many took an answer in, and
/// how many said that what the window shows changed.
#[derive(Debug, PartialEq, Eq)]
struct Polls {
    answered: usize,
    changed: usize,
}

impl Mail {
    /// The account's mail, kept up to date through `servers` and its first pass done.
    fn kept(servers: impl Servers + 'static) -> Self {
        let wake = Wake::default();
        let mut store = MailStore::new();
        store.add_account(account(), Vec::new()).unwrap();
        let now = Timestamp::from_second(1_796_500_000).unwrap();
        let mut mail = Self { store, syncs: Syncs::new(Box::new(servers), wake.clone()), wake, now };
        mail.settle();
        mail
    }

    /// Kept up to date with `server`.
    fn with(server: &DemoServer) -> Self {
        Self::kept(Providers::default().serving(SYNCED, server))
    }

    fn settle(&mut self) -> Polls {
        let mut polls = Polls { answered: 0, changed: 0 };
        loop {
            let calls = self.wake.calls();
            let polled = self.syncs.poll(&mut self.store, Scope::AllInboxes, self.now);
            polls.answered += usize::from(polled.answered);
            polls.changed += usize::from(polled.changed);
            if self.syncs.is_idle() {
                return polls;
            }
            let deadline = rune::time::now() + Duration::from_secs(10);
            assert!(self.wake.wait_past(calls, deadline), "a worker wakes the window as it finishes");
        }
    }

    /// The next full pass, once it is due.
    fn pass(&mut self) -> Polls {
        self.now += FULL_PASS_EVERY + SignedDuration::from_mins(1);
        self.settle()
    }

    /// The pass its server asks for as it says that `scope` changed.
    fn told_of(&mut self, scope: SyncScope) -> Polls {
        self.syncs.mail.tell(&mut self.store, SYNCED, Event::Asked(Ask::Pushed(scope)), self.now);
        self.settle()
    }

    fn status(&self) -> Status {
        self.syncs.status(SYNCED).unwrap()
    }
}

/// A server of an Inbox and so many folders, in which nothing is ever new.
struct Still(usize);

impl Servers for Still {
    fn session(&mut self, _: &Account) -> Option<Box<dyn Session>> {
        Some(Box::new(Self(self.0)))
    }

    fn transport(&mut self, _: &Account) -> Option<Box<dyn Transport>> {
        None
    }

    fn watch(&mut self, _: &Account) -> Option<Box<dyn Watch>> {
        None
    }

    fn calendar(&mut self, _: &Account) -> Option<Box<dyn CalendarSession>> {
        None
    }

    fn revoker(&self, _: &Account) -> Option<Revoker> {
        None
    }
}

impl Session for Still {
    fn mailboxes(&mut self) -> Result<Vec<RemoteMailbox>, ServerError> {
        let inbox = RemoteMailbox::new(name("INBOX"), MailboxRole::Inbox, "INBOX");
        let folder = |n| RemoteMailbox::new(name(&format!("F{n}")), MailboxRole::Custom, format!("F{n}"));
        Ok(std::iter::once(inbox).chain((1..=self.0).map(folder)).collect())
    }

    fn scopes(&self, mailboxes: &[RemoteMailbox]) -> Vec<SyncScope> {
        mailboxes.iter().map(|mailbox| SyncScope::Mailbox(mailbox.id.clone())).collect()
    }

    fn sync(&mut self, scope: &SyncScope, _: &SyncState) -> Result<ChangeSet, ServerError> {
        let cursor = Some(SyncCursor::new("read"));
        Ok(ChangeSet { cursor, reached_end: true, ..ChangeSet::new(scope.clone()) })
    }

    fn older(&mut self, _: &SyncScope, _: &SyncState) -> Result<ChangeSet, ServerError> {
        unreachable!("each folder was read to its end")
    }

    fn perform(&mut self, _: &Call) -> Answered {
        unreachable!("nothing is done to its mail")
    }

    fn save_draft(&mut self, _: &DraftSave, _: &Built) -> Result<SavedCopy, ServerError> {
        unreachable!("no draft is written")
    }

    fn refetch(&mut self, _: &[RemoteRef]) -> Result<Vec<ChangeSet>, ServerError> {
        unreachable!("no message is in doubt")
    }

    fn source(&mut self, _: &RemoteRef) -> Result<Vec<u8>, ServerError> {
        unreachable!("no message is opened")
    }

    fn search(&mut self, _: &ServerSearch, _: &mut dyn FnMut(SearchHits)) -> Result<SearchPage, ServerError> {
        unreachable!("nothing is sought")
    }

    fn search_thread(&mut self, _: &ThreadSearch) -> Result<Vec<ChangeSet>, ServerError> {
        unreachable!("no conversation is opened")
    }
}

#[test]
fn a_pass_that_finds_nothing_new_shows_only_as_it_starts_and_ends() {
    let mut mail = Mail::kept(Still(30));
    let passed = mail.pass();
    assert_eq!(passed.changed, 2, "checking, then up to date: {passed:?}");
    assert_eq!(mail.status(), Status::Updated(Some(mail.now)));
}

#[test]
fn a_scope_its_server_told_of_with_nothing_new_in_it_shows_nowhere() {
    let mut mail = Mail::kept(Still(2));
    assert_eq!(mail.told_of(SyncScope::Mailbox(name("F1"))), Polls { answered: 1, changed: 0 });
}

#[test]
fn mail_that_comes_or_changes_or_goes_shows() {
    let server = server().silent();
    let mut mail = Mail::with(&server);
    server.put(header("m3", 2));
    assert!(mail.told_of(SyncScope::Account).changed > 0, "it came");
    server.put(ore_core::Header { flags: ore_core::Flags::SEEN, ..header("m3", 2) });
    assert_eq!(mail.told_of(SyncScope::Account).changed, 1, "it was read elsewhere");
    server.delete(&RemoteRef::new("m3"));
    assert_eq!(mail.told_of(SyncScope::Account).changed, 1, "it was deleted there");
    assert_eq!(mail.told_of(SyncScope::Account).changed, 0, "nothing more");
}

#[test]
fn a_server_out_of_reach_shows_and_so_does_its_coming_back() {
    let server = server().silent();
    let mut mail = Mail::with(&server);
    server.fail_with(Some(offline()));
    assert!(mail.pass().changed > 0);
    assert!(matches!(mail.status(), Status::Paused { .. }), "{:?}", mail.status());
    server.fail_with(None);
    assert!(mail.pass().changed > 0);
    assert_eq!(mail.status(), Status::Updated(Some(mail.now)));
}

#[test]
fn a_worker_that_stops_shows() {
    let mut mail = Mail::kept(Broken);
    assert!(matches!(mail.status(), Status::Failed(_)), "{:?}", mail.status());
    mail.syncs.refresh(&mut mail.store, &mut CalendarStore::default(), mail.now);
    assert!(mail.settle().changed > 0, "another takes its place, and stops too");
    assert!(matches!(mail.status(), Status::Failed(_)), "{:?}", mail.status());
}

#[test]
fn older_mail_that_turns_out_to_be_gone_is_no_longer_waited_for() {
    let server = server().silent().window(1);
    let mut mail = Mail::with(&server);
    let older = |mail: &Mail| mail.syncs.older_mail(&mail.store, Scope::AllInboxes);
    assert_eq!(older(&mail), OlderMail::Coming);
    server.delete(&RemoteRef::new("m1"));
    assert!(mail.syncs.load_older(&mut mail.store, Scope::AllInboxes, None, mail.now));
    assert!(mail.settle().changed > 0);
    assert_eq!(older(&mail), OlderMail::None);
}
