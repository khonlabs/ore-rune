use crate::request::HOLD;
use crate::{
    Account, AccountId, Action, Call, Change, ChangeSet, Deletion, Directory, Flags, Header, MailIntent, MailStore,
    MailboxId, MessageId, Outcome, Provider, Refile, RemoteMailboxId, Request, Scope, Stage, StoreError, SyncScope,
    Work,
};

use crate::store::sync::tests::{
    HOME, WORK, at, header, home_listing, inbox, listed, mailbox, name, named, reference, upserts, work_listing,
};
use crate::store::tests::{delete_forever, saved};

/// Both accounts with their servers' mail: HOME's server holds "1", "2" and "3" in its Inbox,
/// and WORK's holds "w1" with the Design label in its Inbox. Its changes not yet taken, they save
/// all it holds.
fn unsaved() -> MailStore {
    let mut store = listed();
    let home = vec![header("1", &["INBOX"], 10), header("2", &["INBOX"], 20), header("3", &["INBOX"], 30)];
    store.apply_changes(HOME, upserts(inbox(), home)).unwrap();
    store.apply_changes(WORK, upserts(SyncScope::Account, vec![header("w1", &["INBOX", "Label_1"], 40)])).unwrap();
    store
}

/// [`unsaved`], with nothing to save.
fn synced() -> MailStore {
    let mut store = unsaved();
    store.take_changes();
    store
}

fn act(store: &mut MailStore, action: Action, messages: &[MessageId], seconds: i64) {
    store.apply(&MailIntent::new(action, messages.iter().copied()), at(seconds)).unwrap();
}

/// A call asking `account`'s server for `work`, of the messages it calls `references`.
fn call(account: AccountId, work: Work, references: &[&str], tries: u32) -> Call {
    Call { account, work, references: references.iter().map(|r| reference(r)).collect(), from: None, tries }
}

fn move_to(remote: &str) -> Work {
    Work::Change(Change { set: Flags::empty(), clear: Flags::empty(), refile: Some(Refile::To(vec![name(remote)])) })
}

fn flags(set: Flags) -> Work {
    Work::Change(Change { set, clear: Flags::empty(), refile: None })
}

fn labels(add: &[&str], remove: &[&str]) -> Work {
    let names = |names: &[&str]| names.iter().map(|n| name(n)).collect::<Vec<RemoteMailboxId>>();
    Work::Change(Change {
        set: Flags::empty(),
        clear: Flags::empty(),
        refile: Some(Refile::Labels { add: names(add), remove: names(remove) }),
    })
}

fn done() -> Outcome {
    Outcome::Done { renamed: Vec::new() }
}

fn shown_in(store: &MailStore, id: MessageId) -> Vec<MailboxId> {
    store.message(id).unwrap().mailboxes.clone()
}

#[test]
fn a_change_goes_at_once_when_the_hold_ends_early_and_one_behind_a_request_after_it() {
    let mut store = synced();
    let (one, two) = (named(&store, HOME, "1"), named(&store, HOME, "2"));
    act(&mut store, Action::MarkRead(true), &[one], 0);
    store.end_hold(at(1));
    let read = call(HOME, flags(Flags::SEEN), &["1"], 1);
    assert_eq!(store.claim(HOME, at(1)), std::slice::from_ref(&read));

    act(&mut store, Action::Flag(true), &[one, two], 2);
    store.end_hold(at(3));
    assert_eq!(store.claim(HOME, at(3)), [call(HOME, flags(Flags::FLAGGED), &["2"], 1)], "the first is asked still");
    store.answer(&read, done(), at(3));
    store.end_hold(at(3));
    assert_eq!(store.claim(HOME, at(3)), [call(HOME, flags(Flags::FLAGGED), &["1"], 1)]);
}

#[test]
fn a_change_waits_out_its_hold_then_goes_to_the_server() {
    let mut store = synced();
    let one = named(&store, HOME, "1");
    let archive = mailbox(&store, HOME, "Archive");
    act(&mut store, Action::Archive, &[one], 0);

    assert_eq!(shown_in(&store, one), [archive], "shown at once");
    assert_eq!(store.waiting_since(one), Some(at(0)));
    assert_eq!(store.requests_due(HOME), Some(at(0) + HOLD));
    assert_eq!(store.claim(HOME, at(4)), [], "held for the person to take back");

    assert_eq!(store.claim(HOME, at(5)), [call(HOME, move_to("Archive"), &["1"], 1)]);
    assert_eq!(store.waiting_since(one), None);
    assert!(matches!(store.request(one).unwrap().stage, Stage::Asked { since, tries: 1 } if since == at(5)));
    assert_eq!(store.requests_due(HOME), None, "the answer is awaited");
    assert_eq!(store.claim(HOME, at(6)), [], "and it isn't asked twice");
}

#[test]
fn the_name_a_server_gives_a_message_it_moves_is_its_name_from_then_on() {
    let mut store = synced();
    let one = named(&store, HOME, "1");
    let archive = mailbox(&store, HOME, "Archive");
    act(&mut store, Action::Archive, &[one], 0);
    let calls = store.claim(HOME, at(5));

    store.answer(&calls[0], Outcome::Done { renamed: vec![(reference("1"), reference("Archive/7"))] }, at(6));
    assert_eq!(store.request(one), None);
    assert_eq!(store.message_named(HOME, &reference("1")), None);
    assert_eq!(store.message_named(HOME, &reference("Archive/7")), Some(one));
    let copy = store.server_copy(one).unwrap();
    assert_eq!((&copy.mailboxes, copy.flags), (&vec![archive], Flags::empty()));
    assert_eq!(shown_in(&store, one), [archive]);
    assert_eq!(store.requests_due(HOME), None, "nothing is left to ask");
}

#[test]
fn a_change_taken_back_within_its_hold_never_reaches_the_server() {
    let mut store = synced();
    let one = named(&store, HOME, "1");
    let undo = store.apply(&MailIntent::one(Action::Archive, one), at(0)).unwrap();
    store.undo(&undo, at(2));

    assert_eq!(store.waiting_since(one), None);
    assert_eq!(store.claim(HOME, at(10)), []);
}

#[test]
fn a_change_taken_back_once_asked_asks_the_server_to_change_it_back() {
    let mut store = synced();
    let one = named(&store, HOME, "1");
    let undo = store.apply(&MailIntent::one(Action::Archive, one), at(0)).unwrap();
    let calls = store.claim(HOME, at(5));
    store.answer(&calls[0], done(), at(6));
    store.undo(&undo, at(7));

    assert_eq!(store.claim(HOME, at(12)), [call(HOME, move_to("INBOX"), &["1"], 1)]);
}

#[test]
fn a_move_taken_back_leaves_out_the_label_gone_from_the_server_meanwhile() {
    let mut store = synced();
    let w1 = named(&store, WORK, "w1");
    let (inbox, travel) = (mailbox(&store, WORK, "INBOX"), mailbox(&store, WORK, "Label_2"));
    let design = mailbox(&store, WORK, "Label_1");
    let moved = MailIntent::one(Action::Move { to: travel, from: Some(design) }, w1);
    let undo = store.apply(&moved, at(0)).unwrap();
    let calls = store.claim(WORK, at(5));
    store.answer(&calls[0], done(), at(6));

    let left: Vec<_> = work_listing().into_iter().filter(|m| m.id != name("Label_1")).collect();
    store.replace_mailboxes(WORK, left).unwrap();
    store.undo(&undo, at(7));
    assert_eq!(shown_in(&store, w1), [inbox], "back in the Inbox, without the label that is no more");
    assert_eq!(store.claim(WORK, at(12)), [call(WORK, labels(&["INBOX"], &["Label_2"]), &["w1"], 1)]);
}

#[test]
fn mail_moved_out_of_a_folder_gone_meanwhile_stays_where_it_was_moved() {
    let mut store = synced();
    let one = named(&store, HOME, "1");
    let filed = ChangeSet { placements: vec![(reference("1"), vec![name("Projects")])], ..ChangeSet::new(inbox()) };
    store.apply_changes(HOME, filed).unwrap();
    let undo = store.apply(&MailIntent::one(Action::Snooze { until: at(100) }, one), at(0)).unwrap();
    let calls = store.claim(HOME, at(5));
    store.answer(&calls[0], done(), at(6));

    let left: Vec<_> = home_listing().into_iter().filter(|m| m.id != name("Projects")).collect();
    store.replace_mailboxes(HOME, left).unwrap();
    store.undo(&undo, at(7));
    assert_eq!(shown_in(&store, one), [mailbox(&store, HOME, "Archive")], "the folder it was in is no more");
    assert_eq!(store.snoozed_until(one), Some(at(100)), "and it comes back to the Inbox as it was to");
    assert_eq!(store.claim(HOME, at(12)), []);
}

#[test]
fn what_changes_while_a_request_is_asked_waits_behind_it_as_one_change() {
    let mut store = synced();
    let w1 = named(&store, WORK, "w1");
    act(&mut store, Action::Archive, &[w1], 0);
    assert_eq!(store.claim(WORK, at(5)), [call(WORK, labels(&[], &["INBOX"]), &["w1"], 1)]);

    act(&mut store, Action::Flag(true), &[w1], 6);
    act(&mut store, Action::MarkRead(true), &[w1], 7);
    assert_eq!(store.waiting_since(w1), Some(at(7)), "the hold runs from the last change");
    assert_eq!(store.requests_due(WORK), None, "a request is ahead of it");
    assert_eq!(store.claim(WORK, at(20)), []);

    store.answer(&call(WORK, labels(&[], &["INBOX"]), &["w1"], 1), done(), at(21));
    assert_eq!(store.requests_due(WORK), Some(at(7) + HOLD));
    assert_eq!(store.claim(WORK, at(21)), [call(WORK, flags(Flags::SEEN | Flags::FLAGGED), &["w1"], 1)]);
}

#[test]
fn messages_asked_the_same_go_to_the_server_in_one_call() {
    let mut store = synced();
    let (one, two, three) = (named(&store, HOME, "1"), named(&store, HOME, "2"), named(&store, HOME, "3"));
    act(&mut store, Action::Archive, &[one, three], 0);
    act(&mut store, Action::Flag(true), &[two], 0);

    let calls = store.claim(HOME, at(5));
    assert_eq!(calls, [call(HOME, flags(Flags::FLAGGED), &["2"], 1), call(HOME, move_to("Archive"), &["1", "3"], 1)]);
}

/// How many messages each of `calls` names, with what it asks of them.
fn sizes(calls: &[Call]) -> Vec<(&Work, usize)> {
    calls.iter().map(|call| (&call.work, call.references.len())).collect()
}

#[test]
fn thousands_go_a_lot_at_a_time_and_what_the_person_does_after_goes_with_the_next() {
    let mut store = MailStore::new();
    let outlook = Account::new(HOME, Provider::Microsoft(Directory::Personal), "me@home.example", "Me");
    let most = outlook.provider.changes_at_once();
    store.add_account(outlook, Vec::new()).unwrap();
    store.replace_mailboxes(HOME, home_listing()).unwrap();
    let count = 2 * most + 50;
    let mail = (0..count).map(|n| header(&format!("m{n}"), &["INBOX"], n as i64)).collect();
    store.apply_changes(HOME, upserts(inbox(), mail)).unwrap();
    let here = |store: &MailStore, n: usize| named(store, HOME, &format!("m{n}"));

    let archived: Vec<MessageId> = (0..count - 2).map(|n| here(&store, n)).collect();
    act(&mut store, Action::Archive, &archived, 0);
    let (archive, flag) = (move_to("Archive"), flags(Flags::FLAGGED));
    let first = store.claim(HOME, at(5));
    assert_eq!(sizes(&first), [(&archive, most)]);
    assert_eq!(first[0].from, Some(name("INBOX")), "Outlook would move them from wherever they are");
    assert_eq!(store.requests_due(HOME), Some(at(5)), "the rest is due still");

    let (last, before) = (here(&store, count - 1), here(&store, count - 2));
    act(&mut store, Action::Archive, &[last], 10);
    act(&mut store, Action::Flag(true), &[before], 10);
    store.answer(&first[0], done(), at(16));
    let second = store.claim(HOME, at(16));
    assert_eq!(sizes(&second), [(&flag, 1), (&archive, most - 1)]);
    let asked = &second[1].references;
    assert_eq!(asked[0], reference(&format!("m{}", count - 1)), "the last archived goes ahead of the rest");
    assert!(asked.iter().all(|asked| !first[0].references.contains(asked)));

    second.iter().for_each(|call| store.answer(call, done(), at(20)));
    let third = store.claim(HOME, at(20));
    assert_eq!(sizes(&third), [(&archive, count - 1 - most - (most - 1))]);
    third.iter().for_each(|call| store.answer(call, done(), at(25)));
    assert_eq!((store.requests_due(HOME), store.pending_work(HOME).changes), (None, 0));
}

#[test]
fn the_servers_own_changes_show_beneath_what_waits() {
    let mut store = synced();
    let one = named(&store, HOME, "1");
    act(&mut store, Action::Flag(true), &[one], 0);

    let read_elsewhere = ChangeSet { flags: vec![(reference("1"), Flags::SEEN)], ..ChangeSet::new(inbox()) };
    store.apply_changes(HOME, read_elsewhere).unwrap();
    assert_eq!(store.message(one).unwrap().flags, Flags::SEEN | Flags::FLAGGED, "flagged here, read there");

    let moved_elsewhere =
        ChangeSet { placements: vec![(reference("1"), vec![name("Projects")])], ..ChangeSet::new(inbox()) };
    store.apply_changes(HOME, moved_elsewhere).unwrap();
    assert_eq!(shown_in(&store, one), [mailbox(&store, HOME, "Projects")]);
    assert_eq!(store.waiting_since(one), Some(at(0)), "still to be asked");

    let flagged_elsewhere =
        ChangeSet { flags: vec![(reference("1"), Flags::SEEN | Flags::FLAGGED)], ..ChangeSet::new(inbox()) };
    store.apply_changes(HOME, flagged_elsewhere).unwrap();
    assert_eq!(store.waiting_since(one), None, "the server has it already");
    assert_eq!(store.claim(HOME, at(10)), []);
}

#[test]
fn a_change_made_here_stays_over_what_the_server_reports_until_it_answers() {
    let mut store = synced();
    let one = named(&store, HOME, "1");
    let archive = mailbox(&store, HOME, "Archive");
    act(&mut store, Action::Archive, &[one], 0);
    store.claim(HOME, at(5));

    let reported = upserts(inbox(), vec![header("1", &["INBOX"], 10)]);
    store.apply_changes(HOME, reported).unwrap();
    assert_eq!(shown_in(&store, one), [archive], "the server hasn't answered yet");
    assert!(store.request(one).is_some());
}

#[test]
fn a_refused_change_shows_again_what_the_server_has_with_what_waits_over_it() {
    let mut store = synced();
    let w1 = named(&store, WORK, "w1");
    let (inbox, design) = (mailbox(&store, WORK, "INBOX"), mailbox(&store, WORK, "Label_1"));
    act(&mut store, Action::Trash, &[w1], 0);
    let calls = store.claim(WORK, at(5));
    act(&mut store, Action::Flag(true), &[w1], 6);

    store.answer(&calls[0], Outcome::Refused, at(7));
    assert_eq!(store.request(w1), None);
    let message = store.message(w1).unwrap();
    assert_eq!((message.mailboxes.clone(), message.flags), (vec![inbox, design], Flags::FLAGGED));
    assert_eq!(store.claim(WORK, at(11)), [call(WORK, flags(Flags::FLAGGED), &["w1"], 1)]);
}

#[test]
fn a_message_its_server_wont_archive_is_neither_snoozed_nor_muted() {
    let mut store = synced();
    let (one, two, three) = (named(&store, HOME, "1"), named(&store, HOME, "2"), named(&store, HOME, "3"));
    act(&mut store, Action::Snooze { until: at(9_000) }, &[one, three], 0);
    act(&mut store, Action::Mute(true), &[two], 0);
    let calls = store.claim(HOME, at(5));
    assert_eq!(calls, [call(HOME, move_to("Archive"), &["1", "2", "3"], 1)]);
    let projects = mailbox(&store, HOME, "Projects");
    act(&mut store, Action::Move { to: projects, from: None }, &[three], 6);

    store.answer(&calls[0], Outcome::Refused, at(7));
    let inbox = mailbox(&store, HOME, "INBOX");
    assert_eq!((shown_in(&store, one), store.snoozed_until(one)), (vec![inbox], None), "in the Inbox all along");
    assert_eq!((shown_in(&store, two), store.is_muted(two)), (vec![inbox], false));
    assert!(store.wake_snoozed(at(9_000)).is_empty(), "so nothing marks it unread at its time");
    assert_eq!(shown_in(&store, three), [projects], "where the person moved it since");
}

#[test]
fn a_refused_mark_leaves_a_muted_conversation_muted() {
    let mut store = synced();
    let one = named(&store, HOME, "1");
    act(&mut store, Action::Mute(true), &[one], 0);
    act(&mut store, Action::MoveToInbox, &[one], 1);
    act(&mut store, Action::Flag(true), &[one], 1);
    let calls = store.claim(HOME, at(6));
    assert_eq!(calls, [call(HOME, flags(Flags::FLAGGED), &["1"], 1)]);
    store.answer(&calls[0], Outcome::Refused, at(7));
    assert!(store.is_muted(one), "the person put it back in the Inbox, muted as it is");
}

#[test]
fn a_try_that_fails_for_a_reason_that_passes_is_made_again_later_as_a_retry() {
    let mut store = synced();
    let one = named(&store, HOME, "1");
    act(&mut store, Action::Archive, &[one], 0);
    let calls = store.claim(HOME, at(5));

    store.answer(&calls[0], Outcome::Later, at(6));
    assert_eq!(store.request(one).unwrap().stage, Stage::Due { at: at(21), tries: 1 });
    assert_eq!(store.requests_due(HOME), Some(at(21)));
    assert_eq!(store.claim(HOME, at(20)), []);

    store.hurry(HOME, at(20));
    assert_eq!(store.claim(HOME, at(20)), [call(HOME, move_to("Archive"), &["1"], 2)], "asked as a retry");
}

#[test]
fn a_message_its_server_no_longer_has_goes_as_one_that_vanished_and_its_deletion_is_done() {
    let mut store = synced();
    let [one, two, three] = ["1", "2", "3"].map(|remote| named(&store, HOME, remote));
    act(&mut store, Action::Archive, &[one, two, three], 0);
    let calls = store.claim(HOME, at(5));
    act(&mut store, Action::Flag(true), &[one], 6);
    delete_forever(&mut store, &[two], at(6));

    let of =
        |names: &[&str]| Call { references: names.iter().map(|name| reference(name)).collect(), ..calls[0].clone() };
    store.answer(&of(&["1", "2"]), Outcome::Gone, at(7));
    store.answer(&of(&["3"]), done(), at(7));

    assert!(store.message(one).is_none(), "whatever waited goes with it");
    assert_eq!(shown_in(&store, three), [mailbox(&store, HOME, "Archive")]);
    assert_eq!((store.claim(HOME, at(60)), store.pending_work(HOME).changes), (vec![], 0), "nothing left to delete");
}

#[test]
fn an_answer_to_what_a_message_is_no_longer_asked_is_let_be() {
    let mut store = synced();
    let one = named(&store, HOME, "1");
    act(&mut store, Action::Flag(true), &[one], 0);
    let calls = store.claim(HOME, at(5));
    store.answer(&calls[0], Outcome::Later, at(6));
    let waiting = store.request(one).cloned();

    store.answer(&calls[0], done(), at(7));
    assert_eq!(store.request(one).cloned(), waiting, "the try it answers was answered already");

    let gone = ChangeSet { vanished: vec![reference("1")], ..ChangeSet::new(inbox()) };
    store.apply_changes(HOME, gone).unwrap();
    assert_eq!(store.message(one), None, "gone from the server, it goes with what it was to be asked");
    store.answer(&calls[0], done(), at(8));
    assert_eq!(store.requests_due(HOME), None);
}

#[test]
fn the_servers_word_on_a_moved_message_may_have_come_before_its_answer() {
    let mut store = synced();
    let one = named(&store, HOME, "1");
    act(&mut store, Action::Archive, &[one], 0);
    act(&mut store, Action::Flag(true), &[one], 1);
    let calls = store.claim(HOME, at(6));
    let archived = header("Archive/7", &["Archive"], 10);
    store.apply_changes(HOME, upserts(SyncScope::Mailbox(name("Archive")), vec![archived])).unwrap();
    let copy = named(&store, HOME, "Archive/7");

    store.answer(&calls[0], Outcome::Done { renamed: vec![(reference("1"), reference("Archive/7"))] }, at(7));
    assert_eq!(store.message(copy), None, "the message it came as goes");
    assert_eq!(store.message_named(HOME, &reference("Archive/7")), Some(one), "the one here takes its name");
    assert_eq!(store.message(one).unwrap().flags, Flags::empty(), "as the server has it");
    let archive = mailbox(&store, HOME, "Archive");
    assert_eq!(store.messages_in(Scope::Mailbox(archive)).as_ref(), &[one]);
}

/// A server that calls a message by the mailbox it is in says only that it is gone from there, whether
/// or not Ore's own move took it: the answer to that was lost.
#[test]
fn a_message_whose_move_may_have_been_made_is_looked_for_where_it_went() {
    let archive = || SyncScope::Mailbox(name("Archive"));
    let until = at(3_600);
    let gone_from_inbox = || {
        let mut store = synced();
        let one = named(&store, HOME, "1");
        act(&mut store, Action::Snooze { until }, &[one], 0);
        let calls = store.claim(HOME, at(5));
        store.answer(&calls[0], Outcome::Later, at(6));
        let gone = ChangeSet { vanished: vec![reference("1")], ..ChangeSet::new(inbox()) };
        store.apply_changes(HOME, gone).unwrap();
        assert_eq!(shown_in(&store, one), [mailbox(&store, HOME, "Archive")]);
        assert_eq!(store.claim(HOME, at(3_000)), [], "there is nothing left to move");
        (store, one)
    };

    let (mut store, one) = gone_from_inbox();
    let renamed = Header { message_id: Some("<1@example.com>".to_owned()), ..header("Archive/7", &["Archive"], 10) };
    let found = ChangeSet { upserts: vec![renamed], vanished: vec![reference("1")], ..ChangeSet::new(archive()) };
    let applied = store.apply_changes(HOME, found).unwrap();
    assert_eq!((applied.inserted, applied.arrived), (Vec::new(), Vec::new()), "no other message");
    assert_eq!(store.message_named(HOME, &reference("Archive/7")), Some(one));
    assert_eq!(store.snoozed_until(one), Some(until), "to come back at its time all the same");

    let (mut store, one) = gone_from_inbox();
    let not_there = ChangeSet { vanished: vec![reference("1")], ..ChangeSet::new(archive()) };
    store.apply_changes(HOME, not_there).unwrap();
    assert!(store.message(one).is_none(), "deleted elsewhere, then");
}

/// Never asked, the move can't be why it is gone; and Gmail calls a message the same wherever it is.
#[test]
fn a_message_gone_that_ore_never_moved_goes() {
    let mut store = synced();
    let one = named(&store, HOME, "1");
    act(&mut store, Action::Archive, &[one], 0);
    store.apply_changes(HOME, ChangeSet { vanished: vec![reference("1")], ..ChangeSet::new(inbox()) }).unwrap();
    assert!(store.message(one).is_none());

    let w1 = named(&store, WORK, "w1");
    act(&mut store, Action::Archive, &[w1], 0);
    let calls = store.claim(WORK, at(5));
    store.answer(&calls[0], Outcome::Later, at(6));
    store
        .apply_changes(WORK, ChangeSet { vanished: vec![reference("w1")], ..ChangeSet::new(SyncScope::Account) })
        .unwrap();
    assert!(store.message(w1).is_none());
}

#[test]
fn a_message_deleted_for_good_is_deleted_from_its_server_and_stays_gone() {
    let mut store = synced();
    let one = named(&store, HOME, "1");
    delete_forever(&mut store, &[one], at(0));
    assert_eq!(store.message(one), None);
    assert_eq!(store.requests_due(HOME), Some(at(0)), "with no hold: it can't be taken back");

    let calls = store.claim(HOME, at(0));
    assert_eq!(calls, [call(HOME, Work::DeleteForever, &["1"], 1)]);
    store.apply_changes(HOME, upserts(inbox(), vec![header("1", &["INBOX"], 10)])).unwrap();
    assert_eq!(store.message_named(HOME, &reference("1")), None, "the server still has it, for now");

    store.answer(&calls[0], done(), at(1));
    assert_eq!(store.requests_due(HOME), None);
    assert_eq!(store.pending_work(HOME).changes, 0);
}

#[test]
fn a_message_gmail_keeps_in_its_trash_stays_deleted_here_until_it_is_taken_out_of_there() {
    let mut store = synced();
    let w1 = named(&store, WORK, "w1");
    delete_forever(&mut store, &[w1], at(0));
    let calls = store.claim(WORK, at(0));
    store.answer(&calls[0], done(), at(1));
    assert_eq!((store.requests_due(WORK), store.pending_work(WORK).changes), (None, 0), "nothing more to ask");

    let trashed = || upserts(SyncScope::Account, vec![header("w1", &["TRASH"], 40)]);
    store.apply_changes(WORK, trashed()).unwrap();
    assert_eq!(store.message_named(WORK, &reference("w1")), None, "deleted for good, as the person asked");
    let mut store = MailStore::restore(saved(&{
        let mut all = unsaved().take_changes();
        all.merge(store.take_changes());
        all
    }))
    .unwrap();
    store.apply_changes(WORK, trashed()).unwrap();
    assert_eq!(store.message_named(WORK, &reference("w1")), None, "opened again, too");

    store.apply_changes(WORK, upserts(SyncScope::Account, vec![header("w1", &["INBOX"], 40)])).unwrap();
    let back = named(&store, WORK, "w1");
    assert_eq!(shown_in(&store, back), [mailbox(&store, WORK, "INBOX")], "put back elsewhere, it is wanted");
    delete_forever(&mut store, &[back], at(10));
    assert_eq!(store.claim(WORK, at(10)), [call(WORK, Work::DeleteForever, &["w1"], 1)], "and can go again");
}

#[test]
fn a_message_deleted_for_good_is_remembered_no_longer_than_gmail_keeps_it() {
    let mut store = synced();
    let w1 = named(&store, WORK, "w1");
    delete_forever(&mut store, &[w1], at(0));
    let calls = store.claim(WORK, at(0));
    store.answer(&calls[0], done(), at(1));
    store.take_changes();

    let day = 24 * 60 * 60;
    store.claim(WORK, at(31 * day));
    assert!(store.take_changes().is_empty(), "its Trash may hold it still");
    store.claim(WORK, at(46 * day));
    assert_eq!(store.take_changes().undoomed().collect::<Vec<_>>(), [(WORK, &reference("w1"))]);
}

#[test]
fn a_message_gone_from_its_server_needs_deleting_no_more() {
    let mut store = synced();
    let one = named(&store, HOME, "1");
    delete_forever(&mut store, &[one], at(0));
    store.claim(HOME, at(0));
    store.answer(&call(HOME, Work::DeleteForever, &["1"], 1), Outcome::Later, at(1));

    let gone = ChangeSet { vanished: vec![reference("1")], ..ChangeSet::new(inbox()) };
    store.apply_changes(HOME, gone).unwrap();
    assert_eq!((store.requests_due(HOME), store.claim(HOME, at(100))), (None, Vec::new()));
}

#[test]
fn a_message_deleted_while_its_move_was_asked_is_deleted_under_the_name_the_move_gave_it() {
    let mut store = synced();
    let one = named(&store, HOME, "1");
    act(&mut store, Action::Archive, &[one], 0);
    let calls = store.claim(HOME, at(5));
    delete_forever(&mut store, &[one], at(6));

    store.answer(&calls[0], Outcome::Done { renamed: vec![(reference("1"), reference("Archive/7"))] }, at(7));
    assert_eq!(store.claim(HOME, at(7)), [call(HOME, Work::DeleteForever, &["Archive/7"], 1)]);
}

#[test]
fn a_server_that_refuses_to_delete_a_message_keeps_it() {
    let mut store = synced();
    let one = named(&store, HOME, "1");
    delete_forever(&mut store, &[one], at(0));
    let calls = store.claim(HOME, at(0));
    store.answer(&calls[0], Outcome::Refused, at(1));

    store.apply_changes(HOME, upserts(inbox(), vec![header("1", &["INBOX"], 10)])).unwrap();
    assert!(store.message_named(HOME, &reference("1")).is_some(), "read again, it is back");
}

#[test]
fn a_change_naming_a_mailbox_no_longer_listed_is_dropped() {
    let mut store = synced();
    let one = named(&store, HOME, "1");
    let w1 = named(&store, WORK, "w1");
    let (projects, travel) = (mailbox(&store, HOME, "Projects"), mailbox(&store, WORK, "Label_2"));
    act(&mut store, Action::Move { to: projects, from: None }, &[one], 0);
    act(&mut store, Action::Labels { add: vec![travel], remove: Vec::new() }, &[w1], 0);
    store.claim(WORK, at(5));

    let home: Vec<_> = home_listing().into_iter().filter(|m| m.id != name("Projects")).collect();
    store.replace_mailboxes(HOME, home).unwrap();
    assert_eq!(shown_in(&store, one), [mailbox(&store, HOME, "INBOX")], "where the server has it");
    assert_eq!(store.waiting_since(one), None);

    let work: Vec<_> = work_listing().into_iter().filter(|m| m.id != name("Label_2")).collect();
    store.replace_mailboxes(WORK, work).unwrap();
    assert_eq!(store.request(w1), None);
    assert_eq!(shown_in(&store, w1), [mailbox(&store, WORK, "INBOX"), mailbox(&store, WORK, "Label_1")]);
}

#[test]
fn what_a_change_does_besides_taking_off_a_label_no_longer_listed_is_still_made() {
    let mut store = synced();
    let w1 = named(&store, WORK, "w1");
    let design = mailbox(&store, WORK, "Label_1");
    act(&mut store, Action::Labels { add: Vec::new(), remove: vec![design] }, &[w1], 0);
    act(&mut store, Action::Flag(true), &[w1], 0);
    store.claim(WORK, at(5));
    act(&mut store, Action::Archive, &[w1], 6);

    let work: Vec<_> = work_listing().into_iter().filter(|m| m.id != name("Label_1")).collect();
    store.replace_mailboxes(WORK, work).unwrap();
    assert!(store.message(w1).unwrap().is_flagged() && shown_in(&store, w1).is_empty(), "as the person left it");
    let refile = Refile::Labels { add: Vec::new(), remove: vec![name("INBOX")] };
    let left = Change { set: Flags::FLAGGED, clear: Flags::empty(), refile: Some(refile) };
    assert_eq!(store.claim(WORK, at(11)), [call(WORK, Work::Change(left), &["w1"], 1)]);
}

#[test]
fn a_move_into_a_folder_no_longer_listed_is_dropped_wherever_the_message_shows_since() {
    let mut store = synced();
    let one = named(&store, HOME, "1");
    let (inbox, projects) = (mailbox(&store, HOME, "INBOX"), mailbox(&store, HOME, "Projects"));
    act(&mut store, Action::Move { to: projects, from: None }, &[one], 0);
    store.claim(HOME, at(5));
    act(&mut store, Action::MoveToInbox, &[one], 6);

    let home: Vec<_> = home_listing().into_iter().filter(|m| m.id != name("Projects")).collect();
    store.replace_mailboxes(HOME, home).unwrap();
    assert_eq!(store.request(one), None);
    assert_eq!((shown_in(&store, one), store.waiting_since(one)), (vec![inbox], None), "where the server has it");
}

#[test]
fn what_an_account_has_yet_to_ask_its_server_counts_as_lost_with_it() {
    let mut store = synced();
    let (one, two) = (named(&store, HOME, "1"), named(&store, HOME, "2"));
    act(&mut store, Action::Archive, &[one], 0);
    store.claim(HOME, at(5));
    act(&mut store, Action::Flag(true), &[one], 6);
    delete_forever(&mut store, &[two], at(6));
    assert_eq!(store.pending_work(HOME).changes, 2, "one message changed, one deleted");
    assert_eq!(store.pending_work(WORK).changes, 0);

    store.remove_account(HOME).unwrap();
    let changes = store.take_changes();
    assert_eq!(changes.undoomed().collect::<Vec<_>>(), [(HOME, &reference("2"))]);
    assert_eq!(store.claim(HOME, at(100)), []);
}

#[test]
fn what_a_server_was_being_asked_is_asked_again_when_ore_opens() {
    let mut store = unsaved();
    let (one, two, three) = (named(&store, HOME, "1"), named(&store, HOME, "2"), named(&store, HOME, "3"));
    act(&mut store, Action::Archive, &[one], 0);
    store.claim(HOME, at(5));
    act(&mut store, Action::Flag(true), &[two], 6);
    delete_forever(&mut store, &[three], at(6));
    let changes = store.take_changes();
    assert_eq!(changes.request(one), store.request(one));
    assert_eq!(changes.waiting(two), Some(at(6)));

    let mut reopened = MailStore::restore(saved(&changes)).unwrap();
    assert_eq!(reopened.request(one).unwrap().stage, Stage::Due { at: at(5), tries: 1 });
    assert_eq!(reopened.waiting_since(two), Some(at(6)));
    assert_eq!(
        reopened.claim(HOME, at(11)),
        [
            call(HOME, move_to("Archive"), &["1"], 2),
            call(HOME, flags(Flags::FLAGGED), &["2"], 1),
            call(HOME, Work::DeleteForever, &["3"], 1),
        ]
    );
}

#[test]
fn a_saved_request_must_be_for_a_synced_message_in_its_own_mailboxes() {
    let mut store = unsaved();
    let one = named(&store, HOME, "1");
    let written = saved(&store.take_changes());
    let request = |mailbox| Request {
        change: Change { set: Flags::empty(), clear: Flags::empty(), refile: Some(Refile::To(vec![mailbox])) },
        stage: Stage::first(at(0)),
    };

    let mut unknown = written.clone();
    unknown.requests = vec![(MessageId(99), request(mailbox(&store, HOME, "Archive")))];
    assert_eq!(MailStore::restore(unknown).err(), Some(StoreError::UnknownMessage(MessageId(99))));

    let other = mailbox(&store, WORK, "Label_1");
    let mut elsewhere = written;
    elsewhere.requests = vec![(one, request(other))];
    assert_eq!(MailStore::restore(elsewhere).err(), Some(StoreError::UnknownMailbox(other)));
}

/// Mail that opens as it was saved is worth more than a deletion that contradicts it.
#[test]
fn a_message_saved_both_here_and_as_deleted_is_here_and_isnt_deleted_from_its_server() {
    let mut written = saved(&unsaved().take_changes());
    written.doomed = vec![(HOME, reference("1"), Deletion::first(at(0)))];
    let mut store = MailStore::restore(written).unwrap();
    assert!(store.message_named(HOME, &reference("1")).is_some());
    assert_eq!(store.claim(HOME, at(10)), []);
}
