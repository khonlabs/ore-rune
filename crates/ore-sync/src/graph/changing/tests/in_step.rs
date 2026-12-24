//! What the person does here on its way to Outlook, end to end.

use jiff::SignedDuration;
use ore_core::request::HOLD;
use ore_core::sync::mail::{Ask, Event};
use ore_core::{
    Action, Draft, DraftId, Flags, MailIntent, MessageId, Prefill, Receipt, RemoteMailboxId, RemoteRef, ServerError,
    Stamp, SyncScope,
};
use ore_net::FetchError;

use crate::graph::testing::in_step::{ACCOUNT, InStep, START};
use crate::graph::testing::{Failure, Graph, at, message};
use crate::{Job, Kept, Session, run};

/// A reply to the message Outlook calls `name`, as the person writes one.
fn reply_to(ore: &InStep, name: &str) -> Draft {
    let answered = ore.message(name).message_id.as_deref().map(str::to_owned);
    let prefill =
        Prefill { in_reply_to: answered.clone(), references: answered.into_iter().collect(), ..Prefill::default() };
    let mut draft = Draft::start(DraftId::new("D-1"), &prefill, ore.store.account(ACCOUNT).unwrap());
    draft.to = "ploy@example.com".to_owned();
    draft.subject = "Re: Hi".to_owned();
    draft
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
    ore.syncing.handle(&mut ore.store, Event::Asked(Ask::Pushed(inbox.clone())), ore.now);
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

#[test]
fn mail_answered_here_is_marked_so_in_outlook_and_stays_marked_whatever_comes_of_that() {
    for refuses in [false, true] {
        let graph = Graph::new();
        let ids = arrived(&graph, 1);
        let mut ore = InStep::with(&graph);
        if refuses {
            graph.keep_properties_of_drafts_only();
        }
        let draft = reply_to(&ore, &ids[0]);
        let sent = ore.store.queue(draft, Stamp { date: ore.now, unique: 7 }, ore.now).unwrap();
        ore.store.send_due(ore.now);
        let receipt = Receipt { message_id: "re-hi@outlook.com".to_owned(), kept_as: None };
        ore.store.delivered(sent, &receipt, ore.now);
        ore.now += HOLD;
        let turn = ore.wake();
        assert_eq!(graph.verb_of(&ids[0]), (!refuses).then_some(102));
        assert_eq!((turn.refused, ore.store.pending_work(ACCOUNT).changes), (Vec::new(), 0));

        // A delta round doesn't say it was answered, nor does a listing where Outlook wouldn't have it.
        graph.set_read(&ids[0], true);
        ore.refresh();
        assert_eq!(ore.message(&ids[0]).flags, Flags::SEEN | Flags::ANSWERED);
        let listed = ore.session.refetch(&[RemoteRef::new(ids[0].as_str())]).unwrap();
        listed.into_iter().for_each(|changes| drop(ore.store.apply_changes(ACCOUNT, changes).unwrap()));
        assert_eq!(ore.message(&ids[0]).flags, Flags::SEEN | Flags::ANSWERED);
    }
}

#[test]
fn mail_forwarded_elsewhere_comes_marked_and_keeps_that_once_answered_here() {
    let graph = Graph::new();
    let ids = arrived(&graph, 1);
    graph.set_verb(&ids[0], 104);
    let mut ore = InStep::with(&graph);
    assert_eq!(ore.message(&ids[0]).flags, Flags::FORWARDED);

    let draft = reply_to(&ore, &ids[0]);
    let sent = ore.store.queue(draft, Stamp { date: ore.now, unique: 7 }, ore.now).unwrap();
    ore.store.send_due(ore.now);
    ore.store.delivered(sent, &Receipt { message_id: "re@outlook.com".to_owned(), kept_as: None }, ore.now);
    ore.now += HOLD;
    ore.wake();
    ore.refresh();

    assert_eq!(graph.verb_of(&ids[0]), Some(102), "Outlook keeps what was done last");
    assert_eq!(ore.message(&ids[0]).flags, Flags::FORWARDED | Flags::ANSWERED);
}
