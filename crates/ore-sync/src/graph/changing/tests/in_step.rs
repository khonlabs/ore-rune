//! What the person does here on its way to Outlook, end to end: the store, the account's syncing and the
//! Outlook in memory, with the jobs run in turn as the account's worker would.

use std::sync::Arc;

use jiff::SignedDuration;
use ore_core::request::HOLD;
use ore_core::sync::Event;
use ore_core::{
    Account, AccountId, Action, Directory, MailIntent, MailStore, Message, MessageId, Provider, RemoteMailboxId,
    RemoteRef, ServerError, SyncScope, Timestamp,
};
use ore_net::FetchError;

use crate::graph::GraphSession;
use crate::graph::testing::{Failure, Graph, account, at, message};
use crate::{Job, Session, Syncing, Turn, run};

const ACCOUNT: AccountId = AccountId(1);
/// When the account is first read.
const START: i64 = 1_796_600_000;

/// An account kept in step with an Outlook in memory.
struct InStep {
    store: MailStore,
    syncing: Syncing,
    session: GraphSession,
    now: Timestamp,
}

impl InStep {
    /// The account as its first full pass with `graph` leaves it.
    fn with(graph: &Arc<Graph>) -> Self {
        let now = at(START);
        let mut store = MailStore::new();
        let outlook = Account::new(ACCOUNT, Provider::Microsoft(Directory::Personal), "me@outlook.com", "Me");
        store.add_account(outlook, Vec::new()).unwrap();
        let (syncing, session) = (Syncing::new(ACCOUNT, now), account(graph).session());
        let mut this = Self { store, syncing, session, now };
        this.wake();
        this
    }

    /// Runs `job` and every job after it: what came of them all.
    fn work(&mut self, mut job: Option<Job>) -> Turn {
        let mut all = Turn::default();
        while let Some(next) = job {
            let done = run(&mut self.session as &mut dyn Session, next);
            let turn = self.syncing.finished(&mut self.store, done, self.now);
            all.refused.extend(turn.refused);
            all.unsaved.extend(turn.unsaved);
            job = turn.job;
        }
        all
    }

    /// Does what is due now, and all that follows.
    fn wake(&mut self) -> Turn {
        let job = self.syncing.wake(&mut self.store, self.now);
        self.work(job)
    }

    /// The person asks for mail.
    fn refresh(&mut self) -> Turn {
        let job = self.syncing.handle(&mut self.store, Event::Refresh, self.now);
        self.work(job)
    }

    /// The person does `action` to the messages Outlook calls `names`, and its hold ends.
    fn does(&mut self, action: Action, names: &[&str]) {
        let messages: Vec<MessageId> = names.iter().map(|name| self.id(name).unwrap()).collect();
        self.store.apply(&MailIntent::new(action, messages), self.now).unwrap();
        self.now += HOLD;
    }

    /// The message Outlook calls `name`, as it is here.
    fn id(&self, name: &str) -> Option<MessageId> {
        self.store.message_named(ACCOUNT, &RemoteRef::new(name))
    }

    fn message(&self, name: &str) -> &Message {
        self.store.message(self.id(name).unwrap()).unwrap()
    }

    /// Whether the message Outlook calls `name` is filed in the folder it calls `folder`.
    fn is_in(&self, name: &str, folder: &str) -> bool {
        let folder = self.store.mailbox_named(ACCOUNT, &RemoteMailboxId::new(folder)).unwrap();
        self.message(name).mailboxes == [folder.id]
    }
}

/// `count` messages in the Inbox: their ids, oldest first.
fn arrived(graph: &Graph, count: usize) -> Vec<String> {
    let put = |n: usize| {
        graph.put(&message("ploy@example.com", "Hi", &format!("{n}@x")), "f-inbox", at(START - 999 + n as i64))
    };
    (0..count).map(put).collect()
}

fn names(ids: &[String]) -> Vec<&str> {
    ids.iter().map(String::as_str).collect()
}

#[test]
fn mail_filed_here_that_outlook_no_longer_has_goes_from_here_too() {
    let graph = Graph::new();
    let ids = arrived(&graph, 3);
    let mut ore = InStep::with(&graph);
    graph.purge(&ids[0]);
    graph.delete(&ids[1]);

    ore.does(Action::Archive, &names(&ids));
    let turn = ore.wake();

    assert_eq!((ore.id(&ids[0]), ore.id(&ids[1])), (None, None));
    assert_eq!(graph.folder_of(&ids[1]).as_deref(), Some("f-recoverableitemsdeletions"), "nor is it fetched back");
    assert!(ore.is_in(&ids[2], "f-archive"));
    assert_eq!(turn.refused, []);
    assert_eq!(ore.store.pending_work(ACCOUNT).changes, 0);
}

#[test]
fn mail_thrown_away_elsewhere_meanwhile_is_left_there_and_mail_filed_elsewhere_is_filed_as_here() {
    let graph = Graph::new();
    graph.folder("f-paid", "Paid", "f-inbox");
    let ids = arrived(&graph, 2);
    let mut ore = InStep::with(&graph);
    graph.move_to(&ids[0], "f-deleteditems");
    graph.move_to(&ids[1], "f-paid");

    ore.does(Action::Archive, &names(&ids));
    let turn = ore.wake();
    assert!(ore.is_in(&ids[0], "f-deleteditems"), "heard of at once");
    assert!(ore.is_in(&ids[1], "f-archive"), "what the person did here stands over the rest");
    assert_eq!((turn.refused.len(), ore.store.pending_work(ACCOUNT).changes), (0, 1));

    ore.now += SignedDuration::from_mins(1);
    ore.wake();
    let folder = |id: &String| graph.folder_of(id).unwrap();
    assert_eq!(ids.iter().map(folder).collect::<Vec<_>>(), ["f-deleteditems", "f-archive"]);
    assert_eq!(ore.store.pending_work(ACCOUNT).changes, 0);
}

#[test]
fn a_move_whose_answer_was_lost_is_found_done() {
    let graph = Graph::new();
    let ids = arrived(&graph, 1);
    let mut ore = InStep::with(&graph);
    graph.fail(Failure::cut_off(FetchError::Unanswered("reset".to_owned())).at("$batch").after(1).though_done());

    ore.does(Action::Archive, &names(&ids));
    ore.wake();
    assert_eq!((graph.folder_of(&ids[0]).as_deref(), ore.store.pending_work(ACCOUNT).changes), (Some("f-archive"), 1));

    graph.heal();
    ore.now += SignedDuration::from_mins(5);
    ore.refresh();
    assert!(ore.is_in(&ids[0], "f-archive"));
    assert_eq!(ore.store.pending_work(ACCOUNT).changes, 0);
    assert_eq!(graph.asked_for().iter().filter(|asked| asked.ends_with("/move")).count(), 1);
}

#[test]
fn mail_moved_to_a_folder_gone_in_outlook_stays_where_it_was_and_the_folder_goes() {
    let graph = Graph::new();
    graph.folder("f-paid", "Paid", "f-inbox");
    let ids = arrived(&graph, 1);
    let mut ore = InStep::with(&graph);
    let paid = ore.store.mailbox_named(ACCOUNT, &RemoteMailboxId::new("f-paid")).unwrap().id;
    graph.remove_folder("f-paid");

    ore.does(Action::Move { to: paid, from: None }, &names(&ids));
    let turn = ore.wake();

    assert!(ore.is_in(&ids[0], "f-inbox"));
    assert_eq!(turn.refused.len(), 1);
    assert!(matches!(&turn.refused[0].1, ServerError::Refused(why) if why.contains("folder")), "{:?}", turn.refused);
    assert!(ore.store.mailbox(paid).is_none(), "listed again, the folder is gone");
}

#[test]
fn a_message_outlook_wont_move_shows_as_outlook_has_it_and_the_rest_is_done() {
    let graph = Graph::new();
    let ids = arrived(&graph, 40);
    let mut ore = InStep::with(&graph);
    graph.fail(Failure::refusing(403, "ErrorAccessDenied").at(&format!("/{}/move", ids[7])));

    let messages: Vec<MessageId> = ids.iter().map(|id| ore.id(id).unwrap()).collect();
    ore.store.apply(&MailIntent::new(Action::MarkRead(true), messages), ore.now).unwrap();
    ore.does(Action::Archive, &names(&ids));
    let turn = ore.wake();

    assert!(ore.is_in(&ids[7], "f-inbox"));
    assert!(ore.message(&ids[7]).is_read(), "Outlook took that much of it");
    assert!(ids.iter().filter(|id| **id != ids[7]).all(|id| ore.is_in(id, "f-archive")));
    let refused: Vec<&RemoteRef> = turn.refused.iter().flat_map(|(call, _)| &call.references).collect();
    assert_eq!(refused, [&RemoteRef::new(ids[7].clone())]);
}

#[test]
fn what_was_done_before_the_connection_went_isnt_asked_again() {
    let graph = Graph::new();
    let ids = arrived(&graph, 45);
    let mut ore = InStep::with(&graph);
    graph.fail(Failure::cut_off(FetchError::Unreachable("offline".to_owned())).at("$batch").after(5));

    ore.does(Action::Archive, &names(&ids));
    ore.wake();
    assert_eq!(graph.ids_in("f-archive").len(), 40);
    assert_eq!(ore.store.pending_work(ACCOUNT).changes, 5);

    graph.heal();
    ore.now += SignedDuration::from_mins(5);
    ore.refresh();
    let moves = graph.asked_for().iter().filter(|asked| asked.ends_with("/move")).count();
    assert_eq!((graph.ids_in("f-archive").len(), moves), (45, 50), "the 5 that met no answer, alone");
    assert_eq!(ore.store.pending_work(ACCOUNT).changes, 0);
}

#[test]
fn new_mail_comes_in_between_the_lots_of_a_change_to_hundreds() {
    let graph = Graph::new();
    let ids = arrived(&graph, 200);
    let mut ore = InStep::with(&graph);

    ore.does(Action::MarkRead(true), &names(&ids));
    let mut job = ore.syncing.wake(&mut ore.store, ore.now);
    let new = graph.put(&message("ploy@example.com", "New", "new@x"), "f-inbox", at(START));
    let inbox = SyncScope::Mailbox(RemoteMailboxId::new("f-inbox"));
    ore.syncing.handle(&mut ore.store, Event::Pushed(inbox.clone()), ore.now);
    let mut order = Vec::new();
    while let Some(next) = job {
        order.push(match &next {
            Job::Perform { calls, .. } => calls.iter().map(|call| call.references.len()).sum(),
            Job::Sync { scope, .. } if *scope == inbox => 0,
            other => panic!("{other:?}"),
        });
        let done = run(&mut ore.session as &mut dyn Session, next);
        job = ore.syncing.finished(&mut ore.store, done, ore.now).job;
    }

    assert_eq!(order, [100, 0, 100], "the Inbox is read after the first lot");
    assert!(ore.id(&new).is_some());
    assert!(ids.iter().all(|id| graph.flags_of(id) == Some((true, false))));
}
