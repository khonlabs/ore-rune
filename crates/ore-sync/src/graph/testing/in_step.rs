//! (Tests only.) An account kept in step with the Outlook in memory: the store, the account's syncing and
//! its session, with the jobs run in turn as the account's worker would.

use std::sync::Arc;

use ore_core::request::HOLD;
use ore_core::sync::mail::Event;
use ore_core::{
    Account, AccountId, Action, Directory, Draft, DraftId, MailIntent, MailStore, MailboxRole, Message, MessageId,
    Prefill, Provider, RemoteMailboxId, RemoteRef, Scope, Stamp, Timestamp,
};

use super::{Graph, account, at};
use crate::graph::GraphSession;
use crate::{Job, Kept, News, Session, Syncing, run};

pub(crate) const ACCOUNT: AccountId = AccountId(1);
/// When the account is first read.
pub(crate) const START: i64 = 1_796_600_000;

/// An account kept in step with an Outlook in memory.
pub(crate) struct InStep {
    graph: Arc<Graph>,
    pub(crate) store: MailStore,
    pub(crate) syncing: Syncing,
    pub(crate) session: GraphSession,
    pub(crate) now: Timestamp,
    /// How often a draft was saved, each save its own.
    saves: u128,
}

impl InStep {
    /// The account as its first full pass with `graph` leaves it.
    pub(crate) fn with(graph: &Arc<Graph>) -> Self {
        let now = at(START);
        let mut store = MailStore::new();
        let outlook = Account::new(ACCOUNT, Provider::Microsoft(Directory::Personal), "me@outlook.com", "Me");
        store.add_account(outlook, Vec::new()).unwrap();
        let (syncing, session) = (Syncing::new(ACCOUNT, now), account(graph).session());
        let mut this = Self { graph: graph.clone(), store, syncing, session, now, saves: 0 };
        this.wake();
        this
    }

    /// Runs `job` and every job after it: what came of them all.
    pub(crate) fn work(&mut self, mut job: Option<Job>) -> News {
        self.graph.turn_to(self.now);
        let mut all = News::default();
        while let Some(next) = job {
            let done = run(&mut self.session as &mut dyn Session, next);
            let turn = self.syncing.finished(&mut self.store, done, self.now);
            all.refused.extend(turn.news.refused);
            all.unsaved.extend(turn.news.unsaved);
            job = turn.job;
        }
        all
    }

    /// Does what is due now, and all that follows.
    pub(crate) fn wake(&mut self) -> News {
        let job = self.syncing.wake(&mut self.store, self.now);
        self.work(job)
    }

    /// The person asks for mail.
    pub(crate) fn refresh(&mut self) -> News {
        let job = self.syncing.handle(&mut self.store, Event::Refresh, self.now);
        self.work(job)
    }

    /// The person does `action` to the messages Outlook calls `names`, and its hold ends.
    pub(crate) fn does(&mut self, action: Action, names: &[&str]) {
        let messages: Vec<MessageId> = names.iter().map(|name| self.id(name).unwrap()).collect();
        self.store.apply(&MailIntent::new(action, messages), self.now).unwrap();
        self.now += HOLD;
    }

    /// The message Outlook calls `name`, as it is here.
    pub(crate) fn id(&self, name: &str) -> Option<MessageId> {
        self.store.message_named(ACCOUNT, &RemoteRef::new(name))
    }

    pub(crate) fn message(&self, name: &str) -> &Message {
        self.store.message(self.id(name).unwrap()).unwrap()
    }

    /// Whether the message Outlook calls `name` is filed in the folder it calls `folder`.
    pub(crate) fn is_in(&self, name: &str, folder: &str) -> bool {
        let folder = self.store.mailbox_named(ACCOUNT, &RemoteMailboxId::new(folder)).unwrap();
        *self.message(name).mailboxes == [folder.id]
    }

    /// The person writes `text` in the draft of theirs, "D-1", which is saved now: the message it is.
    pub(crate) fn writes(&mut self, text: &str) -> MessageId {
        let mut draft = Draft::start(DraftId::new("D-1"), &Prefill::default(), self.store.account(ACCOUNT).unwrap());
        draft.to = "ploy@example.com".to_owned();
        draft.subject = "Lunch".to_owned();
        draft.text = text.to_owned();
        self.saves += 1;
        // Each try at uploading a save counts on from the save's number.
        self.store.save_draft(draft, None, Stamp { date: self.now, unique: self.saves * 1000 }).unwrap()
    }

    /// Hands over what waits, once its hold ends, before anything is read.
    pub(crate) fn hands_over(&mut self) -> News {
        self.now += HOLD;
        self.wake()
    }

    /// What is in Drafts here: each by its name in Outlook, none for one it hasn't, and how it starts.
    pub(crate) fn drafts(&self) -> Vec<(String, String)> {
        let drafts = self.store.mailbox_with_role(ACCOUNT, MailboxRole::Drafts).unwrap().id;
        let listed = self.store.messages_in(Scope::Mailbox(drafts));
        let mut drafts: Vec<(String, String)> = (listed.iter())
            .map(|&id| {
                let name = self.store.server_copy(id).and_then(|copy| copy.reference.as_ref()).map(ToString::to_string);
                (name.unwrap_or_default(), self.store.message(id).unwrap().preview.clone())
            })
            .collect();
        drafts.sort();
        drafts
    }
}
